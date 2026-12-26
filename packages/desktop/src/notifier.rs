//! Tells the user about agents that need attention: notifications, which open the conversation when
//! clicked, and the Dock badge. What to tell is decided in `notifications.rs`.

use gpui_kit::*;

use crate::macos;
use crate::notifications::{AttentionLog, detail, notice};
use crate::store::{Connection, OverviewChanged, Store};

pub struct Notifier {
    store: Entity<Store>,
    attention: AttentionLog,
    badge: usize,
    /// The conversation the user was looking at.
    seen: Option<String>,
}

impl Notifier {
    pub fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (window, opened) = (window.window_handle(), store.downgrade());
        // A notification's tag is its agent.
        cx.on_system_notification_response(move |response, cx| {
            cx.activate(true);
            let _ = window.update(cx, |_, window, cx| {
                window.activate_window();
                opened.update(cx, |store, cx| store.select(response.tag.to_string(), cx))
            });
        });
        cx.subscribe(&store, |this, _, _: &OverviewChanged, cx| this.update(cx)).detach();
        cx.observe(&store, |this, store, cx| {
            if store.read(cx).seen() != this.seen.as_deref() {
                this.update(cx);
            }
        })
        .detach();
        Self { store, attention: AttentionLog::default(), badge: 0, seen: None }
    }

    fn update(&mut self, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        // Without the server's list yet, every agent on it would look like news.
        if store.connection == Connection::Connecting {
            return;
        }
        self.seen = store.seen().map(str::to_owned);
        let changes = self.attention.update(&store.agents, self.seen.as_deref());
        self.badge = changes.badge;
        macos::set_dock_badge(self.badge);
        let notifies = macos::can_notify() && store.preferences.read(cx).notifications();
        let raised = if notifies { changes.raised } else { Vec::new() };
        for id in raised {
            let agent = store.agents[&id].clone();
            let open = store.conversation.as_ref().filter(|c| c.agent_id == id && !c.refetching && !c.behind);
            let session = open.and_then(|conversation| conversation.session.as_ref());
            let known = session.and_then(|session| detail(&agent, session));
            let answer = (session.is_none() && agent.attention == "finished")
                .then(|| store.api.last_assistant_text(&id));
            cx.spawn(async move |this, cx| {
                let detail = match answer {
                    Some(answer) => answer.await.ok().flatten(),
                    None => known,
                };
                let notice = notice(&agent, detail);
                macos::authorize_notifications().await;
                this.update(cx, |this, cx| {
                    // macOS drops the badge until the user allows notifications.
                    macos::set_dock_badge(this.badge);
                    // Seen or answered meanwhile.
                    if this.seen.as_ref() != Some(&id) && this.attention.needs_attention(&id) {
                        cx.show_system_notification(SystemNotification {
                            tag: id.into(),
                            title: notice.title.into(),
                            body: notice.body.into(),
                            actions: Vec::new(),
                        });
                    }
                })
            })
            .detach();
        }
        for id in changes.cleared {
            cx.dismiss_system_notification(&id).detach();
        }
    }
}
