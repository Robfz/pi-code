//! The area under the transcript: a stack of panels, each in its own module, over the status line.

use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::*;

use super::agent_state::AgentState;
use super::composer::Composer;
use super::context_meter::ContextMeter;
use super::dialogs::Dialogs;
use super::extension_ui::{statuses, widgets};
use super::live_status::LiveStatus;
use super::model_picker::ModelPicker;
use super::queue::Queue;
use super::status::StatusLine;
use crate::attachments::Source;
use crate::store::Store;

pub struct Dock {
    store: Entity<Store>,
    live_status: Entity<LiveStatus>,
    agent_state: Entity<AgentState>,
    dialogs: Entity<Dialogs>,
    context_meter: Entity<ContextMeter>,
    model_picker: Entity<ModelPicker>,
    queue: Entity<Queue>,
    composer: Entity<Composer>,
    status: Entity<StatusLine>,
}

impl Dock {
    pub fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        Self {
            live_status: cx.new(|cx| LiveStatus::new(store.clone(), cx)),
            agent_state: cx.new(|cx| AgentState::new(store.clone(), window, cx)),
            queue: cx.new(|cx| Queue::new(store.clone(), cx)),
            composer: cx.new(|cx| Composer::new(store.clone(), window, cx)),
            dialogs: cx.new(|cx| Dialogs::new(store.clone(), window, cx)),
            context_meter: cx.new(|cx| ContextMeter::new(store.clone(), cx)),
            model_picker: cx.new(|cx| ModelPicker::new(store.clone(), cx)),
            status: cx.new(|cx| StatusLine::new(store.clone(), cx)),
            store,
        }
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
        let session = self.store.read(cx).session();
        // The transcript's column.
        let column = v_flex()
            .w_full()
            .max_w(px(820.))
            .min_w_0()
            .child(self.live_status.clone())
            .child(self.agent_state.clone())
            .child(self.queue.clone())
            .children(session.and_then(|session| widgets("aboveEditor", session, cx)))
            .children(session.and_then(statuses))
            .child(self.dialogs.clone())
            .child(div().pb_2().child(self.composer.clone()))
            .child(
                h_flex()
                    .pb_2()
                    .justify_between()
                    .child(div().flex_none().child(self.context_meter.clone()))
                    .child(div().min_w_0().child(self.model_picker.clone())),
            )
            .children(session.and_then(|session| widgets("belowEditor", session, cx)));
        v_flex()
            .flex_none()
            .child(div().flex().justify_center().px_6().child(column))
            .child(self.status.clone())
    }
}
