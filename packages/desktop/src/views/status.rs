//! One line with the connection and the open conversation's queue.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

use crate::store::Store;

pub struct StatusLine {
    store: Entity<Store>,
}

impl StatusLine {
    pub fn new(store: Entity<Store>, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        Self { store }
    }
}

impl Render for StatusLine {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = self.store.read(cx);
        let theme = cx.theme();
        let mut color = theme.muted_foreground;
        let mut text = String::from("Read-only");
        if let Some(session) = store.session() {
            let queued = session.live.queue.steering.len() + session.live.queue.follow_up.len();
            if queued > 0 {
                text = format!("{queued} queued");
            }
        }
        if !store.connected {
            color = theme.warning;
            text = "Connecting…".into();
        }
        div()
            .flex_none()
            .px_6()
            .py_2()
            .border_t_1()
            .border_color(theme.border)
            .text_xs()
            .text_color(color)
            .truncate()
            .child(text)
    }
}
