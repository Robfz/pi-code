//! The dialog that asks whether to go to an entry of the session's tree. What it is about is the entry, the agent
//! and its session when it was opened, whatever becomes of the tree: it closes when the conversation leaves the
//! screen or goes to another session.

use std::time::Duration;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::dialog::{DialogFooter, DialogId};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{Disableable as _, v_flex};
use gpui_kit::*;
use pi_code_client::api::ApiError;
use pi_code_client::protocol::Navigated;

use crate::review::Review;
use crate::store::Store;
use crate::views::look::{Look, META, MICRO, STEP, STEP_LINE};
use crate::views::panels::is_narrow;
use crate::views::show_error;

/// How long to wait for the stream to bring the branch that the session went to.
const ARRIVAL: Duration = Duration::from_millis(1500);

/// Why the session can't go to another entry.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Blocked {
    Running,
    NotReady,
}

impl Blocked {
    /// What keeps the open conversation where it is, if anything does.
    pub fn of(store: &Store) -> Option<Self> {
        match store.session() {
            Some(session) if session.live.run.active => Some(Self::Running),
            Some(session) if session.is_ready() && !store.is_behind() => None,
            _ => Some(Self::NotReady),
        }
    }

    pub fn reason(self) -> &'static str {
        match self {
            Self::Running => "A run is in progress — tree actions are disabled until it finishes.",
            Self::NotReady => "pi isn't ready — tree actions are disabled until it is.",
        }
    }
}

/// In a window with room for one of them, puts the conversation in the place of the pane.
pub fn close_narrow_pane(review: &Entity<Review>, agent: &str, window: &Window, cx: &mut App) {
    if is_narrow(window) {
        review.update(cx, |review, cx| review.close_pane(agent, cx));
    }
}

/// Where to go, as it was when it was asked for.
pub struct Target {
    pub agent: String,
    /// The file of the agent's session. A fork has entries of the same ids.
    pub session: Option<String>,
    pub entry: String,
    /// What its row says.
    pub text: SharedString,
}

impl Target {
    /// Whether the conversation on screen is the one that has the entry.
    fn is_on_screen(&self, store: &Store) -> bool {
        store.is_open(&self.agent) && store.session_file(&self.agent) == self.session.as_deref()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum State {
    Asking,
    /// The server has been asked.
    Moving,
    /// The session is there once it has the event with this `seq`.
    Arriving(u64),
    Closed,
}

struct GoHere {
    store: Entity<Store>,
    target: Target,
    summarize: bool,
    state: State,
    blocked: Option<Blocked>,
    dialog: Option<DialogId>,
}

pub fn open(store: &Entity<Store>, target: Target, window: &mut Window, cx: &mut App) {
    let body = cx.new(|cx| {
        cx.observe_in(store, window, GoHere::follow).detach();
        let blocked = Blocked::of(store.read(cx));
        GoHere { store: store.clone(), target, summarize: false, state: State::Asking, blocked, dialog: None }
    });
    let shown = body.clone();
    let id = window.open_dialog(cx, move |dialog, _, cx| {
        let [confirmed, cancelled] = [shown.clone(), shown.clone()];
        dialog
            .title("Go here")
            .close_button(!shown.read(cx).is_moving())
            .child(shown.clone())
            .on_ok(move |_, window, cx| {
                confirmed.update(cx, |this, cx| this.confirm(window, cx));
                false
            })
            .on_cancel(move |_, _, cx| !cancelled.read(cx).is_moving())
    });
    body.update(cx, |this, _| this.dialog = Some(id));
}

impl GoHere {
    fn is_moving(&self) -> bool {
        matches!(self.state, State::Moving | State::Arriving(_))
    }

    fn follow(&mut self, store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) {
        let store = store.read(cx);
        if !self.target.is_on_screen(store) {
            return self.close(window, cx);
        }
        if self.has_arrived(store) {
            return self.arrive(window, cx);
        }
        let blocked = Blocked::of(store);
        if self.blocked != blocked {
            self.blocked = blocked;
            cx.notify();
        }
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state = State::Closed;
        if let Some(dialog) = self.dialog.take() {
            window.close_dialog_by_id(dialog, cx);
        }
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        if self.state != State::Asking || Blocked::of(store).is_some() || !self.target.is_on_screen(store) {
            return;
        }
        let request = store.api.navigate_tree(&self.target.agent, &self.target.entry, self.summarize);
        self.state = State::Moving;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = request.await;
            // Told also when the dialog is gone by then.
            let _ = cx.update(|window, cx| match &result {
                Ok(there) if there.cancelled => {
                    window.push_notification(Notification::info("Navigation cancelled"), cx);
                }
                Ok(_) => {}
                Err(error) => show_error(error, window, cx),
            });
            let _ = this.update_in(cx, |this, window, cx| this.take_in(result, window, cx));
        })
        .detach();
    }

    fn take_in(&mut self, result: Result<Navigated, ApiError>, window: &mut Window, cx: &mut Context<Self>) {
        if self.state != State::Moving {
            return;
        }
        let Some(there) = result.ok().filter(|there| !there.cancelled) else {
            self.state = State::Asking;
            return cx.notify();
        };
        self.state = State::Arriving(there.seq.unwrap_or(0));
        if self.has_arrived(self.store.read(cx)) {
            return self.arrive(window, cx);
        }
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(ARRIVAL).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.is_moving() {
                    this.arrive(window, cx);
                }
            });
        })
        .detach();
    }

    fn has_arrived(&self, store: &Store) -> bool {
        let State::Arriving(seq) = self.state else { return false };
        store.session().is_some_and(|session| session.seq >= seq)
    }

    /// Shows the end of the branch that the session is on, with the focus in the composer.
    fn arrive(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
        let store = self.store.read(cx);
        if let Some(conversation) = &store.conversation {
            conversation.list.set_follow_mode(FollowMode::Tail);
        }
        close_narrow_pane(&store.review.clone(), &self.target.agent, window, cx);
        // The dock gives it to the composer, or to the question in its place.
        window.blur(cx);
    }
}

impl Render for GoHere {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let is_moving = self.is_moving();
        let note = |id: &'static str, text: &'static str| {
            let note = div().id(id).test_support().role(Role::Status).aria_label(text);
            note.text_size(META).text_color(look.muted).child(text)
        };
        let confirm = match (is_moving, self.summarize) {
            (false, _) => "Go here",
            (true, false) => "Moving…",
            (true, true) => "Summarizing…",
        };
        let is_off = is_moving || self.blocked.is_some();
        let footer = DialogFooter::new()
            .child(
                Button::new("cancel")
                    .ghost()
                    .label("Cancel")
                    .disabled(is_moving)
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
            )
            .child(
                Button::new("confirm")
                    .primary()
                    .label(confirm)
                    .disabled(is_off)
                    .on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx))),
            );
        let summarize = Checkbox::new("summarize")
            .label("Summarize the branch you're leaving")
            .checked(self.summarize)
            .disabled(is_moving)
            .child(
                div()
                    .text_size(MICRO)
                    .text_color(look.muted)
                    .child("Keeps a summary of the current branch in the context."),
            )
            .on_change(cx.listener(|this, summarize, _, cx| {
                this.summarize = *summarize;
                cx.notify();
            }));
        let blocked = self.blocked.filter(|_| !is_moving);
        v_flex()
            .gap_4()
            .child(
                div()
                    .id("target")
                    .test_support()
                    .role(Role::Label)
                    .aria_label(self.target.text.clone())
                    .text_size(STEP)
                    .line_height(STEP_LINE)
                    .text_color(look.muted)
                    .line_clamp(3)
                    .child(self.target.text.clone()),
            )
            .child(summarize)
            .children(blocked.map(|blocked| note("blocked", blocked.reason())))
            .children(
                (is_moving && self.summarize).then(|| {
                    note("progress", "Summarizing the branch you're leaving — this can take a while.")
                }),
            )
            .child(footer)
    }
}
