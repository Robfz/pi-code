//! The steering and follow-up messages waiting for pi, and Stop & edit, which takes them back: a
//! port of `packages/web/src/features/conversation/queue-display.tsx`.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::*;
use pi_code_client::user_message::UserMessage;

use super::show_error;
use crate::store::Store;

pub struct Queue {
    store: Entity<Store>,
    stopping: bool,
}

impl Queue {
    pub fn new(store: Entity<Store>, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        Self { store, stopping: false }
    }

    /// Empties the queue into the draft, ahead of its text, and stops the run.
    fn stop_and_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        let Some(agent) = store.conversation.as_ref().map(|c| c.agent_id.clone()) else { return };
        let (api, drafts) = (store.api.clone(), store.drafts.clone());
        self.stopping = true;
        cx.spawn_in(window, async move |this, cx| {
            let result = async {
                let queue = api.clear_queue(&agent).await?;
                drafts.update(cx, |drafts, cx| {
                    let current = drafts.get(&agent).map(|draft| draft.text.clone());
                    let texts: Vec<String> = [queue.steering, queue.follow_up, current.into_iter().collect()]
                        .into_iter()
                        .flatten()
                        .filter(|text| !text.trim().is_empty())
                        .collect();
                    drafts.replace(&agent, texts.join("\n\n"), cx);
                });
                api.abort(&agent).await
            }
            .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.stopping = false;
                if let Err(error) = result {
                    show_error(error, window, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for Queue {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = v_flex().gap_1();
        let Some(session) = self.store.read(cx).session() else { return list };
        let queue = &session.live.queue;
        let steering = queue.steering.iter().map(|text| ("Steer", text));
        let messages: Vec<_> = steering.chain(queue.follow_up.iter().map(|text| ("Queued", text))).collect();
        if messages.is_empty() {
            return list;
        }
        let theme = cx.theme();
        list.pb_2()
            .children(messages.into_iter().map(|(kind, text)| {
                let label = UserMessage::split(text).pr.unwrap_or_else(|| text.clone());
                h_flex()
                    .gap_2()
                    .px_2p5()
                    .py_1()
                    .rounded_lg()
                    .bg(theme.muted.opacity(0.5))
                    .text_xs()
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.muted_foreground)
                            .child(kind),
                    )
                    .child(div().min_w_0().truncate().child(label.replace('\n', " ")))
            }))
            .child(
                h_flex().justify_end().child(
                    Button::new("stop-and-edit")
                        .ghost()
                        .xsmall()
                        .icon(IconName::Undo)
                        .label("Stop & edit")
                        .disabled(self.stopping)
                        .on_click(cx.listener(|this, _, window, cx| this.stop_and_edit(window, cx))),
                ),
            )
    }
}
