//! The area under the transcript: a stack of panels, each in its own module, over the status line.

use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::*;

use super::composer::Composer;
use super::queue::Queue;
use super::status::StatusLine;
use crate::attachments::Source;
use crate::store::Store;

pub struct Dock {
    queue: Entity<Queue>,
    composer: Entity<Composer>,
    status: Entity<StatusLine>,
}

impl Dock {
    pub fn new(store: &Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            queue: cx.new(|cx| Queue::new(store.clone(), cx)),
            composer: cx.new(|cx| Composer::new(store.clone(), window, cx)),
            status: cx.new(|cx| StatusLine::new(store.clone(), cx)),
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
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // The transcript's column.
        let column = v_flex()
            .w_full()
            .max_w(px(820.))
            .min_w_0()
            .pt_2()
            .child(self.queue.clone())
            .child(self.composer.clone())
            .child(self.status.clone());
        h_flex().flex_none().w_full().justify_center().px_6().child(column)
    }
}
