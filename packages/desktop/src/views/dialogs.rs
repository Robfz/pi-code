//! Extension dialogs, one at a time in arrival order.
//!
//! An answer that reached the server hides its dialog right away; the server's `ui_resolved`
//! removes it from the store. The server also resolves expired dialogs, so one whose countdown is
//! at 0 stays until then: this machine's clock may be off.
//!
//! A dialog that takes the focus from a text field takes no keys until the typing stops, so what was
//! meant for the field doesn't answer it.

use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IconName, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::api::DialogAnswer;
use pi_code_client::live::PendingDialog;

use super::clock::{countdown, next_second};
use super::linkify::linkified;
use super::{card, has_overlay, show_error};
use crate::conversation::Conversation;
use crate::store::Store;

/// Without a key for this long, the user stopped typing.
pub const TYPING_PAUSE: Duration = Duration::from_millis(600);

fn text(dialog: &PendingDialog, key: &str) -> SharedString {
    dialog.request.get(key).and_then(|value| value.as_str()).unwrap_or_default().to_owned().into()
}

/// Shows the open conversation's first unanswered dialog.
pub struct Dialogs {
    store: Entity<Store>,
    shown: Option<Entity<Dialog>>,
    /// The unanswered dialogs of other conversations that were shown, with what was typed in them.
    left: Vec<Entity<Dialog>>,
}

impl Dialogs {
    pub fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_in(&store, window, |this, _, window, cx| this.sync(window, cx)).detach();
        Self { store, shown: None, left: Vec::new() }
    }

    /// Focuses the dialog, if there is one.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        if let Some(shown) = &self.shown {
            shown.update(cx, |shown, cx| shown.focus_body(window, cx));
        }
    }

    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        let conversation = store.conversation.as_ref();
        let mut waiting = conversation.into_iter().flat_map(Conversation::waiting_dialogs);
        let next = waiting.next();
        let more = waiting.count();

        if let Some(shown) = &self.shown {
            if next.is_some_and(|dialog| dialog.id() == Some(shown.read(cx).id.as_ref())) {
                shown.update(cx, |shown, cx| shown.set_more(more, cx));
                return;
            }
        } else if next.is_none() {
            return;
        }

        // Until the snapshot lands, whether the conversation's dialogs still wait isn't known.
        let known = conversation.filter(|c| c.session.is_some()).map(|c| c.agent_id.clone());
        let next = next.cloned().zip(known.clone());
        self.left.extend(self.shown.take());
        let kept = next.as_ref().and_then(|(dialog, agent)| {
            let is_next = |left: &Entity<Dialog>| {
                let left = left.read(cx);
                left.agent == *agent && dialog.id() == Some(left.id.as_ref())
            };
            self.left.iter().position(is_next).map(|ix| self.left.swap_remove(ix))
        });
        let agents = &self.store.read(cx).agents;
        self.left.retain(|left| {
            let agent = &left.read(cx).agent;
            known.as_ref() != Some(agent) && agents.contains_key(agent)
        });
        self.shown = match (kept, next) {
            (Some(kept), _) => {
                kept.update(cx, |kept, cx| {
                    kept.set_more(more, cx);
                    kept.take_focus(window, cx);
                });
                Some(kept)
            }
            (None, Some((dialog, agent))) => {
                let store = self.store.clone();
                Some(cx.new(|cx| Dialog::new(store, agent, &dialog, more, window, cx)))
            }
            (None, None) => None,
        };
        cx.notify();
    }
}

impl Render for Dialogs {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().children(self.shown.clone().map(|shown| div().pb_2().child(shown)))
    }
}

enum Body {
    Select { options: Vec<(SharedString, FocusHandle)>, scroll: ScrollHandle },
    Confirm { message: SharedString, no: FocusHandle, yes: FocusHandle },
    Input(Entity<InputState>),
    Editor(Entity<TextareaState>),
}

struct Dialog {
    store: Entity<Store>,
    agent: String,
    id: SharedString,
    title: SharedString,
    /// When the server gives up on it (ms since the epoch).
    expires_at: Option<f64>,
    body: Body,
    /// How many dialogs wait behind this one.
    more: usize,
    /// An answer is on its way.
    busy: bool,
    focus: FocusHandle,
    /// Until the user stops typing in the field that had the focus.
    typing: Option<Task<()>>,
    tick: Option<Task<()>>,
}

impl Dialog {
    fn new(
        store: Entity<Store>,
        agent: String,
        dialog: &PendingDialog,
        more: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let body = match text(dialog, "method").as_ref() {
            "select" => {
                let options = dialog.request.get("options").and_then(|options| options.as_array());
                let options = options.into_iter().flatten().filter_map(|option| option.as_str());
                Body::Select {
                    options: options.map(|option| (option.to_owned().into(), cx.focus_handle())).collect(),
                    scroll: ScrollHandle::new(),
                }
            }
            "confirm" => Body::Confirm {
                message: text(dialog, "message"),
                no: cx.focus_handle(),
                yes: cx.focus_handle(),
            },
            "input" => {
                let input = cx.new(|cx| InputState::new(window, cx).placeholder(text(dialog, "placeholder")));
                cx.subscribe_in(&input, window, |this, _, event, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        this.submit(window, cx);
                    }
                })
                .detach();
                Body::Input(input)
            }
            _ => {
                let editor =
                    cx.new(|cx| TextareaState::new(window, cx).default_value(text(dialog, "prefill")));
                cx.subscribe_in(&editor, window, |this, _, event, window, cx| {
                    if matches!(event, InputEvent::PressEnter { secondary: true, .. }) {
                        this.submit(window, cx);
                    }
                })
                .detach();
                Body::Editor(editor)
            }
        };
        let mut this = Self {
            store,
            agent,
            id: text(dialog, "id"),
            title: text(dialog, "title"),
            expires_at: dialog.expires_at,
            body,
            more,
            busy: false,
            focus: cx.focus_handle(),
            typing: None,
            tick: None,
        };
        this.take_focus(window, cx);
        this
    }

    fn set_more(&mut self, more: usize, cx: &mut Context<Self>) {
        if self.more != more {
            self.more = more;
            cx.notify();
        }
    }

    /// Takes the focus when the dialog comes up, possibly in the middle of a word.
    fn take_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.typing = window.has_focused_input(cx).then(|| Self::wait_for_pause(window, cx));
        if !has_overlay(window, cx) {
            self.focus_body(window, cx);
        }
    }

    fn wait_for_pause(window: &Window, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(TYPING_PAUSE).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.typing = None;
                if this.focus.is_focused(window) {
                    this.focus_body(window, cx);
                }
            });
        })
    }

    /// Focuses what takes the answer; while the user types, the dialog itself, which has no use for
    /// text. A modal dialog keeps the focus.
    fn focus_body(&self, window: &mut Window, cx: &mut App) {
        if window.has_active_dialog(cx) {
            return;
        }
        let target = match &self.body {
            _ if self.typing.is_some() => self.focus.clone(),
            Body::Select { options, .. } => options.first().map_or(&self.focus, |(_, focus)| focus).clone(),
            Body::Confirm { no, .. } => no.clone(),
            Body::Input(input) => input.focus_handle(cx),
            Body::Editor(editor) => editor.focus_handle(cx),
        };
        target.focus(window, cx);
    }

    /// Answers with the text of an input or editor.
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = match &self.body {
            Body::Input(input) => input.read(cx).value(),
            Body::Editor(editor) => editor.read(cx).value(),
            Body::Select { .. } | Body::Confirm { .. } => return,
        };
        self.answer(DialogAnswer::Value(value.into()), window, cx);
    }

    /// Not while an answer is on its way, nor before it is known that the dialog still waits.
    fn takes_answer(&self, cx: &App) -> bool {
        !self.busy && !self.store.read(cx).is_behind()
    }

    /// Sends the answer. If that fails, the dialog stays, to try again.
    fn answer(&mut self, answer: DialogAnswer, window: &mut Window, cx: &mut Context<Self>) {
        if !self.takes_answer(cx) {
            return;
        }
        self.busy = true;
        cx.notify();
        let sent = self.store.read(cx).api.answer_dialog(&self.agent, &self.id, answer);
        cx.spawn_in(window, async move |this, cx| {
            let error = sent.await.err();
            let gone = error.as_ref().is_some_and(|error| error.code() == Some("dialog_not_found"));
            let _ = cx.update(|window, cx| {
                match &error {
                    Some(_) if gone => {
                        window.push_notification(Notification::info("This dialog is no longer pending"), cx)
                    }
                    Some(error) => show_error(error, window, cx),
                    None => {}
                }
                let _ = this.update(cx, |this, cx| {
                    if error.is_none() || gone {
                        let id = this.id.to_string();
                        this.store.update(cx, |store, cx| store.dialog_answered(id, cx));
                    } else {
                        this.busy = false;
                        cx.notify();
                    }
                });
            });
        })
        .detach();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.typing.is_some() && self.focus.is_focused(window) {
            self.typing = Some(Self::wait_for_pause(window, cx));
            return cx.stop_propagation();
        }
        // A key held since the previous dialog isn't for this one.
        if event.keystroke.modifiers.modified() || (event.is_held && event.keystroke.key == "escape") {
            return;
        }
        let key = event.keystroke.key.as_str();
        match &self.body {
            _ if key == "escape" => self.answer(DialogAnswer::Cancelled, window, cx),
            Body::Select { options, scroll } if !options.is_empty() => {
                let last = options.len() - 1;
                let focused = options.iter().position(|(_, focus)| focus.is_focused(window));
                let target = match key {
                    "up" => focused.map_or(last, |ix| ix.checked_sub(1).unwrap_or(last)),
                    "down" => focused.map_or(0, |ix| if ix == last { 0 } else { ix + 1 }),
                    "home" => 0,
                    "end" => last,
                    _ => {
                        let number = key.parse().ok().filter(|_| !event.is_held);
                        let option = number.and_then(|number: usize| options.get(number.checked_sub(1)?));
                        if let Some((option, _)) = option {
                            self.answer(DialogAnswer::Value(option.to_string()), window, cx);
                        }
                        return;
                    }
                };
                options[target].1.focus(window, cx);
                scroll.scroll_to_item(target);
            }
            Body::Confirm { no, yes, .. } => match key {
                "left" => no.focus(window, cx),
                "right" => yes.focus(window, cx),
                _ => return,
            },
            _ => return,
        }
        cx.stop_propagation();
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = !self.takes_answer(cx);
        let waiting = (self.more > 0).then(|| {
            div()
                .id("waiting")
                .role(Role::Label)
                .aria_label(format!("{} more waiting", self.more))
                .test_support()
                .flex_none()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(format!("{} more waiting", self.more))
        });
        h_flex()
            .items_start()
            .gap_2()
            .child(div().flex_1().min_w_0().font_weight(FontWeight::MEDIUM).child(linkified(
                "title",
                &self.title,
                cx,
            )))
            .child(
                h_flex()
                    .flex_none()
                    .gap_2()
                    .children(waiting)
                    .children(self.expires_at.map(|at| countdown(at, cx)))
                    .child(
                        Button::new("close")
                            .ghost()
                            .small()
                            .icon(IconName::Close)
                            .accessibility_label("Close")
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.answer(DialogAnswer::Cancelled, window, cx);
                            })),
                    ),
            )
    }

    fn render_options(
        &self,
        options: &[(SharedString, FocusHandle)],
        scroll: &ScrollHandle,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let busy = !self.takes_answer(cx);
        let muted = cx.theme().muted_foreground;
        let buttons = options.iter().enumerate().map(|(ix, (option, focus))| {
            let answer = option.to_string();
            let number = if ix < 9 { (ix + 1).to_string() } else { String::new() };
            Button::new(("option", ix))
                .ghost()
                .role(Role::ListBoxOption)
                .accessibility_label(option.clone())
                .track_focus(focus)
                .disabled(busy)
                .w_full()
                .h_auto()
                .min_h(px(36.))
                .py_2()
                .when(focus.is_focused(window), |button| button.bg(cx.theme().muted))
                .child(
                    h_flex()
                        .w_full()
                        .items_start()
                        .gap_2()
                        .child(div().flex_none().w_3().text_color(muted).child(number))
                        .child(div().flex_1().min_w_0().whitespace_normal().child(option.clone())),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.answer(DialogAnswer::Value(answer.clone()), window, cx);
                }))
        });
        // The padding leaves room for the focus ring, which the scroll area clips.
        div().relative().m(px(-4.)).vertical_scrollbar(scroll).child(
            v_flex()
                .id("options")
                .role(Role::ListBox)
                .p_1()
                .max_h(window.viewport_size().height * 0.5)
                .overflow_y_scroll()
                .track_scroll(scroll)
                .gap_0p5()
                .children(buttons),
        )
    }

    fn render_body(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let busy = !self.takes_answer(cx);
        let answer = |answer: DialogAnswer| {
            cx.listener(move |this, _: &ClickEvent, window, cx| this.answer(answer.clone(), window, cx))
        };
        let buttons = |first: Button, second: Button| {
            h_flex().justify_end().gap_2().child(first.disabled(busy)).child(second.primary().disabled(busy))
        };
        let submit = || {
            buttons(
                Button::new("cancel").ghost().label("Cancel").on_click(answer(DialogAnswer::Cancelled)),
                Button::new("submit")
                    .label("Submit")
                    .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
            )
        };
        match &self.body {
            Body::Select { options, scroll } => {
                self.render_options(options, scroll, window, cx).into_any_element()
            }
            Body::Confirm { message, no, yes } => v_flex()
                .gap_4()
                .child(
                    div()
                        .id("message")
                        .max_h(window.viewport_size().height * 0.5)
                        .overflow_y_scroll()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(linkified("message-text", message, cx)),
                )
                .child(buttons(
                    Button::new("no")
                        .outline()
                        .label("No")
                        .track_focus(no)
                        .on_click(answer(DialogAnswer::Confirmed(false))),
                    Button::new("yes")
                        .label("Yes")
                        .track_focus(yes)
                        .on_click(answer(DialogAnswer::Confirmed(true))),
                ))
                .into_any_element(),
            Body::Input(input) => v_flex()
                .gap_4()
                .child(Input::new(input).aria_label(self.title.clone()).disabled(busy))
                .child(submit())
                .into_any_element(),
            Body::Editor(editor) => v_flex()
                .gap_4()
                .child(
                    Textarea::new(editor)
                        .aria_label(self.title.clone())
                        .disabled(busy)
                        .h(window.viewport_size().height * 0.4)
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_sm(),
                )
                .child(submit())
                .into_any_element(),
        }
    }
}

impl Render for Dialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.tick = self.expires_at.map(|at| next_second(at, cx));
        card(cx)
            .id("dialog")
            .role(Role::Dialog)
            .aria_label(self.title.clone())
            .test_support()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .p_4()
            .gap_3()
            .child(self.render_header(cx))
            .child(self.render_body(window, cx))
    }
}
