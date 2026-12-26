//! The area under the transcript: a stack of panels, each in its own module.
//!
//! While the conversation waits for an answer, the dialog or trust prompt takes the composer's place.

use gpui_kit::component::{ActiveTheme as _, WindowExt as _, v_flex};
use gpui_kit::*;

use super::agent_state::AgentState;
use super::column;
use super::composer::Composer;
use super::dialogs::Dialogs;
use super::extension_ui::{statuses, widgets};
use super::queue::Queue;
use crate::attachments::Source;
use crate::store::Store;

pub struct Dock {
    store: Entity<Store>,
    agent_state: Entity<AgentState>,
    queue: Entity<Queue>,
    dialogs: Entity<Dialogs>,
    composer: Entity<Composer>,
}

/// Whether the conversation has a dock: one that can't be read has its error alone.
fn is_shown(store: &Store) -> bool {
    store.conversation.as_ref().is_some_and(|conversation| conversation.error.is_none())
}

impl Dock {
    pub fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut was_shown = false;
        cx.observe_in(&store, window, move |this, store, window, cx| {
            let is_shown = is_shown(store.read(cx));
            if is_shown != was_shown {
                was_shown = is_shown;
                this.show(is_shown, window, cx);
            }
            cx.notify();
        })
        .detach();
        cx.on_focus_lost(window, Self::take_focus).detach();
        Self {
            agent_state: cx.new(|cx| AgentState::new(store.clone(), window, cx)),
            queue: cx.new(|cx| Queue::new(store.clone(), cx)),
            // Before the dialogs, which take the focus from it.
            composer: cx.new(|cx| Composer::new(store.clone(), window, cx)),
            dialogs: cx.new(|cx| Dialogs::new(store.clone(), window, cx)),
            store,
        }
    }

    /// The dock comes to the screen, where it takes a focus that nothing has, or leaves it. gpui says that the
    /// focus is lost only of what was drawn with it, which a conversation that fails at once wasn't.
    fn show(&mut self, is_shown: bool, window: &mut Window, cx: &mut Context<Self>) {
        let focused = window.focused(cx);
        if is_shown && focused.is_none() {
            self.take_focus(window, cx);
        } else if !is_shown && focused.is_some_and(|focused| self.composer.read(cx).has_focus(&focused, cx)) {
            window.blur(cx);
        }
    }

    /// What had the focus is gone, such as an answered dialog: the next question gets it, else the
    /// composer. Without a conversation that can be shown nothing does.
    fn take_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            return;
        }
        // With the focus on what isn't on screen, Tab goes nowhere.
        if !is_shown(self.store.read(cx)) {
            return window.blur(cx);
        }
        if self.store.read(cx).is_asking() {
            self.agent_state.update(cx, |state, cx| state.focus(window, cx));
            self.dialogs.update(cx, |dialogs, cx| dialogs.focus(window, cx));
        } else {
            self.composer.update(cx, |composer, cx| composer.focus(window, cx));
        }
        // gpui doesn't draw a focus moved here.
        window.defer(cx, |window, _| window.refresh());
    }

    /// Makes `area` attach the files dropped on it.
    pub fn accept_files(dock: &Entity<Self>, area: Div, cx: &App) -> Div {
        let composer = dock.read(cx).composer.clone();
        let highlight = cx.theme().drop_target;
        area.drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(highlight))
            .on_drag_move::<ExternalPaths>(|drag, window, cx| {
                // After a key press gpui has nothing hovered, and so nothing dropped on, until the
                // mouse moves. A drag from another app isn't a move to it.
                if window.last_input_was_keyboard() {
                    let moved = PlatformInput::MouseMove(drag.event.clone());
                    window.defer(cx, |window, cx| {
                        window.dispatch_event(moved, cx);
                    });
                }
            })
            .on_drop(move |files: &ExternalPaths, window, cx| {
                let files = files.paths().iter().cloned().map(Source::Path).collect();
                composer.update(cx, |composer, cx| composer.attach(files, window, cx));
            })
    }
}

impl Render for Dock {
    /// Each panel pads its own bottom, so one that shows nothing takes no room.
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = self.store.read(cx);
        let session = store.session();
        let asking = store.is_asking();
        let panels = v_flex()
            .children((!asking).then(|| self.queue.clone()))
            .children(session.and_then(|session| widgets("aboveEditor", session, cx)))
            .children(session.and_then(statuses))
            .child(self.agent_state.clone())
            .child(self.dialogs.clone())
            .children((!asking).then(|| div().pb_2().child(self.composer.clone())))
            .children(session.and_then(|session| widgets("belowEditor", session, cx)));
        column(panels).flex_none().pt_2().pb_2()
    }
}
