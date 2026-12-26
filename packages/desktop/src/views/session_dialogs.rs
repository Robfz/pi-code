//! The dialogs of a conversation's session: rename, compact, fork, stats, and closing.

use std::cell::OnceCell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::description_list::DescriptionList;
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::*;
use pi_code_client::protocol::{ForkMessage, SessionStats};

use super::confirmation::name_in_title;
use super::{OwnDialog, error_text};
use crate::format;
use crate::session_actions::SessionActions;
use crate::store::Store;
use crate::visible::{cut, visible, visible_lines};

/// The most characters of a message to fork from: more than its three lines have.
const PREVIEW: usize = 400;

/// The body of a dialog.
trait Body: Render {
    /// Enter, where the focused control has no use for it.
    fn confirm(&mut self, _: &mut Window, _: &mut Context<Self>) {}
}

/// Opens the dialog that `build` makes for the conversation on screen. It closes when that
/// conversation leaves the screen.
fn open<V: Body>(
    store: &Entity<Store>,
    title: &'static str,
    window: &mut Window,
    cx: &mut App,
    build: impl FnOnce(SessionActions, OwnDialog, &mut Window, &mut Context<V>) -> V,
) {
    let Some(session) = store.read(cx).session() else { return };
    let agent_id = session.agent.id.clone();
    let actions = SessionActions { store: store.clone(), agent_id: agent_id.clone() };
    let dialog = OwnDialog::default();
    let body = cx.new(|cx| build(actions, dialog.clone(), window, cx));
    let watch = Rc::new(OnceCell::new());
    // Held by the dialog, so the store is observed as long as it is open.
    let held = watch.clone();
    let id = window.open_dialog(cx, move |dialog, _, _| {
        let _ = &held;
        let confirmed = body.clone();
        dialog.title(title).child(body.clone()).on_ok(move |_, window, cx| {
            confirmed.update(cx, |body, cx| body.confirm(window, cx));
            false
        })
    });
    dialog.is(id);
    let subscription = window.observe(store, cx, move |store, window, cx| {
        if !store.read(cx).is_open(&agent_id) {
            dialog.close(window, cx);
        }
    });
    let _ = watch.set(subscription);
}

/// Closes `dialog` once `action` took effect; until then, or when it failed, the dialog stays.
/// The action goes on if the user closes the dialog first.
fn close_after<V: 'static>(
    action: Task<bool>,
    dialog: OwnDialog,
    window: &Window,
    cx: &mut Context<V>,
    set_busy: fn(&mut V, bool),
) {
    cx.spawn_in(window, async move |this, cx| {
        let done = action.await;
        let _ = this.update_in(cx, |this, window, cx| {
            set_busy(this, false);
            cx.notify();
            if done {
                dialog.close(window, cx);
            }
        });
    })
    .detach();
}

fn description(text: &'static str, cx: &App) -> Div {
    div().text_sm().text_color(cx.theme().muted_foreground).child(text)
}

fn loading() -> Div {
    h_flex().gap_2().text_sm().child(Spinner::new().small()).child("Loading…")
}

fn footer(dialog: &OwnDialog, busy: bool, confirm: Button) -> DialogFooter {
    let cancel = Button::new("cancel").ghost().label("Cancel").disabled(busy);
    let dialog = dialog.clone();
    DialogFooter::new()
        .child(cancel.on_click(move |_, window, cx| dialog.close(window, cx)))
        .child(confirm.primary())
}

/// Closes a conversation with `close`, after asking when that loses something: its run or its draft.
pub fn confirm_close(
    store: &Entity<Store>,
    agent: &str,
    running: bool,
    title: &str,
    window: &mut Window,
    cx: &mut App,
    close: impl Fn(&mut Window, &mut App) + 'static,
) {
    let draft = store.read(cx).drafts.read(cx).get(agent);
    let written = draft.is_some_and(|draft| !draft.text.trim().is_empty());
    let attached = draft.map_or(0, |draft| draft.attachments.len());
    let Some(loss) = closing_loses(running, written, attached) else { return close(window, cx) };
    let title = SharedString::from(format!("Close {}?", name_in_title(title)));
    let description = SharedString::from(format!("{loss} The conversation stays in the list."));
    let close = Rc::new(close);
    window.open_alert_dialog(cx, move |alert, _, _| {
        let close = close.clone();
        alert
            .title(title.clone())
            .description(description.clone())
            .confirm()
            .ok_text("Close")
            .ok_variant(ButtonVariant::Danger)
            .on_ok(move |_, window, cx| {
                close(window, cx);
                true
            })
    });
}

/// What closing a conversation costs, given whether it is running and what its unsent draft has.
fn closing_loses(running: bool, written: bool, attached: usize) -> Option<String> {
    let files = match attached {
        0 => None,
        1 => Some("1 attachment".to_owned()),
        count => Some(format!("{count} attachments")),
    };
    let draft = match (written, files) {
        (false, None) => None,
        (true, None) => Some("Its unsent message is lost.".to_owned()),
        (true, Some(files)) => Some(format!("Its unsent message and {files} are lost.")),
        (false, Some(files)) if attached == 1 => Some(format!("Its {files} is lost.")),
        (false, Some(files)) => Some(format!("Its {files} are lost.")),
    };
    let run = running.then(|| "Its run stops.".to_owned());
    let losses: Vec<_> = run.into_iter().chain(draft).collect();
    (!losses.is_empty()).then(|| losses.join(" "))
}

// ---------------------------------------------------------------------------
// Rename

pub fn open_rename(store: &Entity<Store>, window: &mut Window, cx: &mut App) {
    let name = store.read(cx).session().and_then(|s| s.agent.session_name.clone()).unwrap_or_default();
    open(store, "Rename session", window, cx, |actions, dialog, window, cx| {
        Rename::new(actions, dialog, name, window, cx)
    });
}

struct Rename {
    actions: SessionActions,
    dialog: OwnDialog,
    name: Entity<InputState>,
    busy: bool,
}

impl Rename {
    fn new(
        actions: SessionActions,
        dialog: OwnDialog,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).default_value(name));
        cx.subscribe(&name, |_, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        Self { actions, dialog, name, busy: false }
    }
}

impl Body for Rename {
    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value();
        let name = name.trim();
        if name.is_empty() || self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let action = self.actions.rename(name, window, cx);
        close_after(action, self.dialog.clone(), window, cx, |this, busy| this.busy = busy);
    }
}

impl Render for Rename {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let blank = self.name.read(cx).value().trim().is_empty();
        let save = Button::new("save").label("Save").disabled(blank || self.busy);
        v_flex().gap_4().child(Input::new(&self.name).id("session-name").aria_label("Session name")).child(
            footer(
                &self.dialog,
                self.busy,
                save.on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx))),
            ),
        )
    }
}

// ---------------------------------------------------------------------------
// Compact

pub fn open_compact(store: &Entity<Store>, window: &mut Window, cx: &mut App) {
    open(store, "Compact context", window, cx, |actions, dialog, window, cx| {
        let placeholder = "Instructions for the summary (optional)";
        let instructions = cx.new(|cx| TextareaState::new(window, cx).placeholder(placeholder).rows(4));
        Compact { actions, dialog, instructions, busy: false }
    });
}

struct Compact {
    actions: SessionActions,
    dialog: OwnDialog,
    instructions: Entity<TextareaState>,
    busy: bool,
}

impl Body for Compact {
    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let instructions = self.instructions.read(cx).value();
        let action = self.actions.compact(&instructions, window, cx);
        close_after(action, self.dialog.clone(), window, cx, |this, busy| this.busy = busy);
    }
}

impl Render for Compact {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = Button::new("compact").label("Compact").disabled(self.busy);
        // One that turns would draw the window for minutes.
        let compact = if self.busy { compact.icon(IconName::LoaderCircle) } else { compact };
        v_flex()
            .gap_4()
            .child(description("Summarizes the conversation so far to free up context.", cx))
            .child(Textarea::new(&self.instructions).aria_label("Instructions (optional)"))
            .child(footer(
                &self.dialog,
                self.busy,
                compact.on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx))),
            ))
    }
}

// ---------------------------------------------------------------------------
// Fork

pub fn open_fork(store: &Entity<Store>, window: &mut Window, cx: &mut App) {
    open(store, "Fork from a message", window, cx, |actions, dialog, _, cx| {
        let request = actions.api(cx).fork_messages(&actions.agent_id);
        cx.spawn(async move |this: WeakEntity<Fork>, cx| {
            let messages = request.await;
            let _ = this.update(cx, |this, cx| {
                let preview = |message: ForkMessage| {
                    (message.entry_id, visible_lines(&cut(message.text.trim(), PREVIEW)))
                };
                this.messages = Some(match messages {
                    Ok(messages) => Ok(messages.into_iter().map(preview).collect()),
                    Err(error) => Err(visible_lines(&error.to_string())),
                });
                cx.notify();
            });
        })
        .detach();
        Fork { actions, dialog, messages: None, busy: false }
    });
}

struct Fork {
    actions: SessionActions,
    dialog: OwnDialog,
    /// The entry and the start of each. None while they load.
    messages: Option<Result<Vec<(String, SharedString)>, SharedString>>,
    busy: bool,
}

impl Body for Fork {}

impl Fork {
    fn render_message(
        &self,
        entry: &str,
        text: &SharedString,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let entry = entry.to_owned();
        Button::new(SharedString::from(entry.clone()))
            .outline()
            .disabled(self.busy)
            .accessibility_label(text.clone())
            .h_auto()
            .w_full()
            .justify_start()
            .py_2()
            .child(div().w_full().min_w_0().text_left().line_clamp(3).child(text.clone()))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.busy = true;
                cx.notify();
                let action = this.actions.fork(&entry, window, cx);
                close_after(action, this.dialog.clone(), window, cx, |this, busy| this.busy = busy);
            }))
    }
}

impl Render for Fork {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let about = "Starts a new session from before the chosen message; its text goes into the composer.";
        let body = v_flex().gap_2().child(description(about, cx).pb_2());
        match &self.messages {
            None => body.child(loading()),
            Some(Err(message)) => body.child(error_text(message.clone(), cx).text_sm()),
            Some(Ok(messages)) if messages.is_empty() => {
                body.child(description("No messages to fork from.", cx))
            }
            Some(Ok(messages)) => {
                body.children(messages.iter().rev().map(|(entry, text)| self.render_message(entry, text, cx)))
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Stats

pub fn open_stats(store: &Entity<Store>, window: &mut Window, cx: &mut App) {
    let known = store.read(cx).session().and_then(|s| s.stats.clone());
    open(store, "Session", window, cx, |actions, dialog, _, cx| {
        let request = actions.api(cx).session_stats(&actions.agent_id);
        cx.spawn(async move |this: WeakEntity<Stats>, cx| {
            let stats = request.await;
            let _ = this.update(cx, |this, cx| {
                match stats {
                    Ok(stats) => this.stats = Some(stats),
                    Err(error) => this.error = Some(visible_lines(&error.to_string())),
                }
                cx.notify();
            });
        })
        .detach();
        Stats { dialog, stats: known, error: None }
    });
}

struct Stats {
    dialog: OwnDialog,
    /// The last ones known until the current ones arrive.
    stats: Option<SessionStats>,
    error: Option<SharedString>,
}

impl Body for Stats {
    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dialog.close(window, cx);
    }
}

fn stats_rows(stats: &SessionStats) -> Vec<(&'static str, String)> {
    let tokens = &stats.tokens;
    let count = format::tokens;
    let mut rows = vec![
        ("Session id", stats.session_id.clone()),
        (
            "Messages",
            format!(
                "{} user · {} assistant · {} total",
                stats.user_messages, stats.assistant_messages, stats.total_messages
            ),
        ),
        ("Tool calls", format!("{} ({} results)", stats.tool_calls, stats.tool_results)),
        ("Tokens", format!("{} in · {} out", count(tokens.input), count(tokens.output))),
        ("Cache", format!("{} read · {} write", count(tokens.cache_read), count(tokens.cache_write))),
        ("Total tokens", count(tokens.total)),
        ("Cost", format::cost(stats.cost)),
    ];
    if let Some(file) = &stats.session_file {
        rows.insert(0, ("File", visible(file.clone()).into()));
    }
    if let Some(usage) = &stats.context_usage {
        let window = count(usage.context_window);
        let context = match (usage.tokens, usage.percent) {
            (Some(tokens), Some(percent)) => {
                format!("{} / {window} ({}%)", count(tokens), percent.round())
            }
            _ => format!("? / {window}"),
        };
        rows.push(("Context", context));
    }
    rows
}

impl Render for Stats {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = div().text_sm();
        match (&self.stats, &self.error) {
            (Some(stats), _) => {
                let mono = cx.theme().mono_font_family.clone();
                let list = DescriptionList::horizontal().columns(1).bordered(false).label_width(px(110.));
                body.child(stats_rows(stats).into_iter().fold(list, |list, (label, value)| {
                    let value = div().font_family(mono.clone()).text_xs().child(value);
                    list.item(label, value.into_any_element(), 1)
                }))
            }
            (None, Some(message)) => body.child(error_text(message.clone(), cx).text_sm()),
            (None, None) => body.child(loading()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::closing_loses;

    #[test]
    fn closing_says_what_is_lost() {
        assert_eq!(closing_loses(false, false, 0), None);
        let loses = |running, written, attached| closing_loses(running, written, attached).unwrap();
        assert_eq!(loses(true, false, 0), "Its run stops.");
        assert_eq!(loses(false, true, 0), "Its unsent message is lost.");
        assert_eq!(loses(true, true, 1), "Its run stops. Its unsent message and 1 attachment are lost.");
        assert_eq!(loses(false, false, 1), "Its 1 attachment is lost.");
        assert_eq!(loses(false, false, 2), "Its 2 attachments are lost.");
    }
}
