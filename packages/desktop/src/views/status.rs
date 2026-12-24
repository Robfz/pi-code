//! One line saying what the open conversation is doing.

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
            let run = &session.live.run;
            if let Some(dialog) = session.live.dialogs.first() {
                let title = dialog.request.get("title").and_then(|t| t.as_str()).unwrap_or("a question");
                color = theme.warning;
                text = format!("Waiting for an answer in the web client: {title}");
            } else if let Some(retry) = &run.retry {
                color = theme.warning;
                text = format!("Retry {}/{}: {}", retry.attempt, retry.max_attempts, retry.error_message);
            } else if run.compaction.is_some() {
                text = "Compacting…".into();
            } else if run.active {
                color = theme.info;
                let queued = session.live.queue.steering.len() + session.live.queue.follow_up.len();
                text = if queued > 0 { format!("Working… {queued} queued") } else { "Working…".into() };
            } else if let Some(error) = &run.last_error {
                color = theme.danger;
                text.clone_from(error);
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
