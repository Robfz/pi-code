//! The question before something is lost: the kit's alert, over whatever is on screen by the time it is
//! answered.
//!
//! It can come up while the user does something else, as the second question about a worktree does. So it can only
//! be cancelled until no key came for a moment: neither what is typed, nor a double click on what led to it, nor a
//! click meant for what was there before answers it. It is the same again once a dialog over it is closed. Enter
//! confirms only on the button itself.

use std::cell::Cell;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::{DialogFooter, DialogId};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, WindowExt as _, v_flex};
use gpui_kit::*;

use super::dialogs::TYPING_PAUSE;
use crate::visible::visible;

/// A name in a title has this many characters at most. A conversation's can be a whole message.
const NAME: usize = 160;

pub struct Question {
    pub title: SharedString,
    /// Its paragraphs. They are shown whole, and scroll when they have to.
    pub text: Vec<SharedString>,
    /// What the button that confirms it says.
    pub confirm: &'static str,
}

/// Asks, and runs `confirmed` if the user does, once.
pub fn ask(
    question: Question,
    window: &mut Window,
    cx: &mut App,
    confirmed: impl FnOnce(&mut Window, &mut App) + 'static,
) {
    let Question { title, text, confirm } = question;
    let answer = cx.new(|cx| Answer::new(confirm, Box::new(confirmed), window, cx));
    let takes_focus = Cell::new(true);
    let id = window.open_alert_dialog(cx, {
        let answer = answer.clone();
        move |alert, window, cx| {
            if takes_focus.replace(false) {
                answer.read(cx).focus.clone().focus(window, cx);
            }
            let paragraphs = text.iter().enumerate().map(|(ix, text)| {
                div()
                    .id(("question", ix))
                    .test_support()
                    .role(Role::Label)
                    .aria_label(text.clone())
                    .child(text.clone())
            });
            let text =
                v_flex().gap_2().text_sm().text_color(cx.theme().muted_foreground).children(paragraphs);
            alert.title(title.clone()).child(text).footer(answer.clone()).on_ok(|_, _, _| false)
        }
    });
    answer.update(cx, |answer, cx| {
        answer.dialog = Some(id);
        // The dialog has it from the start.
        answer.surface = window.focused(cx);
    });
}

/// A name for a title, which can be anyone's text of any length.
pub fn name_in_title(name: &str) -> String {
    let name = visible(name.to_owned());
    match name.char_indices().nth(NAME) {
        Some((end, _)) => format!("{}…", &name[..end]),
        None => name.into(),
    }
}

type Confirmed = Box<dyn FnOnce(&mut Window, &mut App)>;

/// The buttons of a question.
struct Answer {
    confirm: &'static str,
    /// None once it was confirmed.
    confirmed: Option<Confirmed>,
    dialog: Option<DialogId>,
    /// Of the dialog. What has the focus is in the one on top.
    surface: Option<FocusHandle>,
    is_on_top: bool,
    /// Has the focus while it waits.
    focus: FocusHandle,
    cancel: FocusHandle,
    /// Until it can be confirmed.
    waiting: Option<Task<()>>,
}

impl Answer {
    fn new(confirm: &'static str, confirmed: Confirmed, window: &Window, cx: &mut Context<Self>) -> Self {
        Self {
            confirm,
            confirmed: Some(confirmed),
            dialog: None,
            surface: None,
            is_on_top: true,
            focus: cx.focus_handle(),
            cancel: cx.focus_handle(),
            waiting: Some(Self::wait(window, cx)),
        }
    }

    fn wait(window: &Window, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(TYPING_PAUSE).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.waiting = None;
                if this.focus.is_focused(window) {
                    this.cancel.focus(window, cx);
                }
                cx.notify();
            });
        })
    }

    fn close(&self, window: &mut Window, cx: &mut App) {
        if let Some(id) = self.dialog {
            window.close_dialog_by_id(id, cx);
        }
    }
}

impl Render for Answer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_on_top = self.surface.as_ref().is_none_or(|surface| surface.contains_focused(window, cx));
        if is_on_top && !self.is_on_top {
            self.waiting = Some(Self::wait(window, cx));
        }
        self.is_on_top = is_on_top;
        let can_confirm = is_on_top && self.waiting.is_none();
        let cancel = Button::new("cancel")
            .label("Cancel")
            .track_focus(&self.cancel)
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let confirm = Button::new("confirm").danger().label(self.confirm).disabled(!can_confirm).on_click(
            cx.listener(|this, _, window, cx| {
                this.close(window, cx);
                if let Some(confirmed) = this.confirmed.take() {
                    confirmed(window, cx);
                }
            }),
        );
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, _, window, cx| {
                if this.waiting.is_some() {
                    this.waiting = Some(Self::wait(window, cx));
                }
            }))
            .child(DialogFooter::new().child(cancel).child(confirm))
    }
}
