//! Tells the user about agents that need attention: notifications, which open the conversation when
//! clicked, and the Dock badge. What to tell is decided in `notifications.rs`.

use gpui_kit::*;
use pi_code_client::session::Session;

use crate::macos;
use crate::notifications::{AttentionLog, notice};
use crate::store::{OverviewChanged, Store};

pub struct Notifier {
    store: Entity<Store>,
    attention: AttentionLog,
    badge: usize,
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
        Self { store, attention: AttentionLog::default(), badge: 0 }
    }

    fn update(&mut self, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        let changes = self.attention.update(&store.agents, store.seen());
        self.badge = changes.badge;
        macos::set_dock_badge(self.badge);
        for id in changes.raised {
            let agent = store.agents[&id].clone();
            let snapshot = store.api.agent_snapshot(&id);
            cx.spawn(async move |this, cx| {
                let session = snapshot.await.ok().map(|snapshot| Session::from(*snapshot));
                let notice = notice(&agent, session.as_ref());
                macos::authorize_notifications().await;
                this.update(cx, |this, cx| {
                    // macOS drops the badge until the user allows notifications.
                    macos::set_dock_badge(this.badge);
                    // Seen or answered meanwhile.
                    if this.attention.needs_attention(&id) {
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
