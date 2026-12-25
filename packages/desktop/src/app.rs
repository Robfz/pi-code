//! The window: conversations on the left, one conversation on the right.

use std::time::Duration;

use gpui_kit::component::button::Button;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, Theme, h_flex, v_flex};
use gpui_kit::*;
use pi_code_client::api::Api;

use crate::conversation::Conversation;
use crate::notifier::Notifier;
use crate::place::Place;
use crate::review::OpenFailed;
use crate::store::Store;
use crate::views::{
    Dock, HEADER_HEIGHT, Header, JumpToEnd, Notices, ProjectPicker, SIDEBAR_WIDTH, SearchSessions, Sidebar,
    Transcript, error_text, show_error, window_title,
};
use crate::visible::visible;

#[cfg(test)]
mod tests;

pub struct PiCode {
    store: Entity<Store>,
    sidebar: Entity<Sidebar>,
    header: Entity<Header>,
    transcript: Entity<Transcript>,
    jump_to_end: Entity<JumpToEnd>,
    dock: Entity<Dock>,
    _notifier: Entity<Notifier>,
    _place: Entity<Place>,
}

/// The caret stops blinking when nothing was typed for this long.
const CARET_IDLE: Duration = Duration::from_secs(5);

pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    let theme = Theme::global_mut(cx);
    // Clear of the session menu.
    theme.notification.placement = Anchor::TopCenter;
    // Every blink draws the window, and while it is drawn macOS keeps over 100 MB of graphics memory.
    theme.cursor_blink = theme.cursor_blink.with_idle_timeout(CARET_IDLE);
}

/// Opens the window where it was, on the conversation of `agent` or else on the one last open.
pub fn open(
    api: Api,
    agent: Option<String>,
    cx: &mut App,
) -> Task<Result<(AnyWindowHandle, Entity<PiCode>)>> {
    let place = Place::read(api.base(), cx);
    gpui_kit::open_window(place.window_options(cx), cx, move |window, cx| {
        Theme::sync_system_appearance(Some(window), cx);
        window
            .observe_window_appearance(|window, cx| Theme::sync_system_appearance(Some(window), cx))
            .detach();
        window.set_window_title("Pi Code");
        cx.new(|cx| PiCode::new(api, agent, place, window, cx))
    })
}

impl PiCode {
    fn new(
        api: Api,
        agent: Option<String>,
        place: Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let store = cx.new(|cx| Store::new(api, cx));
        store.update(cx, |store, cx| store.set_window_active(window.is_window_active(), cx));
        store.update(cx, |store, _| store.restore(place.conversation()));
        if let Some(id) = agent {
            // Showing a conversation asks for the window's dialogs, which it has once it is open.
            let store = store.clone();
            window.defer(cx, move |_, cx| store.update(cx, |store, cx| store.select(id, cx)));
        }
        cx.observe_window_activation(window, |this, window, cx| {
            let active = window.is_window_active();
            this.store.update(cx, |store, cx| store.set_window_active(active, cx));
        })
        .detach();
        let review = store.read(cx).review.clone();
        cx.subscribe_in(&review, window, |_, _, OpenFailed(error), window, cx| {
            // It can quote git and GitHub.
            let lines: Vec<_> = error.lines().map(|line| visible(line.to_owned())).collect();
            show_error(lines.join("\n"), window, cx);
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
            jump_to_end: cx.new(|_| JumpToEnd::new(store.clone())),
            dock: cx.new(|cx| Dock::new(store.clone(), window, cx)),
            _notifier: cx.new(|cx| Notifier::new(store.clone(), window, cx)),
            _place: cx.new(|cx| place.follow(&store, window, cx)),
            store,
        }
    }
}

impl Render for PiCode {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = self.store.read(cx);
        let main = v_flex().flex_1().min_w_0().h_full();
        let muted = cx.theme().muted_foreground;
        // Every frame renders this view. A cached one is only rendered when it changed, so typing in
        // the composer doesn't render the transcript, nor a streamed answer the sidebar.
        let fixed = || StyleRefinement::default().flex_none();
        let sidebar = self.sidebar.clone().cached(fixed().w(SIDEBAR_WIDTH).h_full());
        let header = self.header.clone().cached(fixed().w_full().h(HEADER_HEIGHT));
        let main = match &store.conversation {
            None => main.child(
                v_flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_4()
                    .text_sm()
                    .text_color(muted)
                    .child("Pick a conversation or start a new one")
                    .child(ProjectPicker::button("start-conversation", self.store.clone())),
            ),
            Some(Conversation { error: Some(error), .. }) => main.child(
                v_flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_4()
                    .px_6()
                    .text_sm()
                    .child(error_text(error.clone(), cx))
                    .child(Button::new("retry").label("Try again").on_click(
                        cx.listener(|this, _, _, cx| this.store.update(cx, |store, cx| store.retry(cx))),
                    )),
            ),
            Some(conversation) if conversation.session.is_none() => main
                .child(
                    h_flex()
                        .flex_1()
                        .justify_center()
                        .gap_2()
                        .text_sm()
                        .text_color(muted)
                        .child(Spinner::new().small())
                        .child("Loading…"),
                )
                .child(self.dock.clone()),
            // The composer of an empty conversation sits in the middle.
            Some(conversation) if conversation.is_empty() => {
                let room = || div().flex_1().min_h_0();
                let main = main.child(header).child(room()).child(self.dock.clone());
                Dock::accept_files(&self.dock, main.child(room()), cx)
            }
            Some(_) => {
                let transcript = self.transcript.clone().cached(StyleRefinement::default().size_full());
                // The button is beside the transcript: inside, a change of it would render the rows.
                let transcript = div().relative().w_full().flex_1().min_h_0().child(transcript);
                let transcript = transcript.child(self.jump_to_end.clone());
                let main = main.child(header).child(transcript).child(self.dock.clone());
                Dock::accept_files(&self.dock, main, cx)
            }
        };
        h_flex()
            .on_action(cx.listener(|this, _: &SearchSessions, window, cx| {
                this.sidebar.update(cx, |sidebar, cx| sidebar.focus_search(window, cx));
            }))
            .size_full()
            .items_start()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(sidebar)
            .child(main)
    }
}
