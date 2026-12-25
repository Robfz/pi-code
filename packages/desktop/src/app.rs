//! The window: conversations on the left, one conversation on the right.

use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::*;
use pi_code_client::api::Api;

use crate::notifier::Notifier;
use crate::store::Store;
use crate::views::{Dock, Header, Notices, Sidebar, Transcript, window_title};

#[cfg(test)]
mod tests;

pub struct PiCode {
    store: Entity<Store>,
    sidebar: Entity<Sidebar>,
    header: Entity<Header>,
    transcript: Entity<Transcript>,
    dock: Entity<Dock>,
    _notifier: Entity<Notifier>,
}

impl PiCode {
    pub fn new(api: Api, agent: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = cx.new(|cx| Store::new(api, cx));
        store.update(cx, |store, cx| {
            store.set_window_active(window.is_window_active());
            if let Some(id) = agent {
                store.select(id, cx);
            }
        });
        cx.observe_window_activation(window, |this, window, cx| {
            let active = window.is_window_active();
            this.store.update(cx, |store, _| store.set_window_active(active));
        })
        .detach();
        let mut notices = Notices::default();
        let mut title = String::new();
        cx.observe_in(&store, window, move |_, store, window, cx| {
            notices.show_new(&store, window, cx);
            let current = window_title(store.read(cx));
            if current != title {
                window.set_window_title(&current);
                title = current;
            }
            cx.notify();
        })
        .detach();
        Self {
            sidebar: cx.new(|cx| Sidebar::new(store.clone(), window, cx)),
            header: cx.new(|cx| Header::new(store.clone(), cx)),
            transcript: cx.new(|cx| Transcript::new(store.clone(), cx)),
            dock: cx.new(|cx| Dock::new(store.clone(), window, cx)),
            _notifier: cx.new(|cx| Notifier::new(store.clone(), window, cx)),
            store,
        }
    }
}

impl Render for PiCode {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = self.store.read(cx);
        let main = v_flex().flex_1().min_w_0().h_full();
        let main = if store.session().is_some() {
            // Cached, so typing in the composer doesn't render the transcript.
            let transcript =
                self.transcript.clone().cached(StyleRefinement::default().w_full().flex_1().min_h_0());
            Dock::accept_files(&self.dock, main.child(self.header.clone()).child(transcript), cx)
        } else {
            let hint = if store.conversation.is_some() { "Loading…" } else { "Select a conversation" };
            main.child(h_flex().flex_1().justify_center().text_color(cx.theme().muted_foreground).child(hint))
        };
        h_flex()
            .size_full()
            .items_start()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.sidebar.clone())
            .child(main.child(self.dock.clone()))
    }
}
