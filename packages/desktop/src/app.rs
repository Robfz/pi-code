//! The window: conversations on the left, one conversation on the right, with its review beside it.

use std::time::Duration;

use gpui_kit::base::ElementExt as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, Theme, ThemeMode, h_flex, v_flex};
use gpui_kit::*;
use pi_code_client::api::Api;

use crate::commands::{self, Command};
use crate::conversation::{Conversation, Question};
use crate::notifier::Notifier;
use crate::palettes;
use crate::place::Place;
use crate::preferences::{Preferences, ThemeChanged, ThemeChoice};
use crate::review::OpenFailed;
use crate::store::{Failed, Started, Store};
use crate::views::panels::{Panels, is_narrow};
use crate::views::title_bar::title_bar;
use crate::views::{
    Dock, HEADER_HEIGHT, Header, JumpToEnd, Keyboard, Notices, ReviewPane, Sidebar, Transcript, closed,
    error_text, show_error, start_screen, window_title,
};

#[cfg(test)]
mod tests;

actions!(app, [OpenSettings, Quit]);

pub struct PiCode {
    store: Entity<Store>,
    sidebar: Entity<Sidebar>,
    header: Entity<Header>,
    transcript: Entity<Transcript>,
    jump_to_end: Entity<JumpToEnd>,
    dock: Entity<Dock>,
    pane: Entity<ReviewPane>,
    keyboard: Entity<Keyboard>,
    /// The conversation that waits for an answer in a window too narrow for the pane as well, and to what.
    asking: Option<(String, Question)>,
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
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &OpenSettings, cx| commands::run_from_menu(Command::Settings, cx));
    cx.bind_keys([KeyBinding::new("cmd-q", Quit, None), KeyBinding::new("cmd-,", OpenSettings, None)]);
    // The menu shows the keys that are bound by now.
    cx.set_menus([Menu::new("Pi Code").items([
        MenuItem::action("Settings…", OpenSettings),
        MenuItem::separator(),
        MenuItem::action("Quit Pi Code", Quit),
    ])]);
}

/// Shows the theme that is chosen, and the next one when that or macOS changes.
fn follow_theme(preferences: &Entity<Preferences>, window: &mut Window, cx: &mut App) {
    fn show(preferences: &Entity<Preferences>, window: &mut Window, cx: &mut App) {
        palettes::show(preferences.read(cx).palette(), cx);
        match preferences.read(cx).theme() {
            ThemeChoice::System => Theme::sync_system_appearance(Some(window), cx),
            ThemeChoice::Light => Theme::change(ThemeMode::Light, Some(window), cx),
            ThemeChoice::Dark => Theme::change(ThemeMode::Dark, Some(window), cx),
        }
    }
    show(preferences, window, cx);
    let chosen = preferences.clone();
    window.observe_window_appearance(move |window, cx| show(&chosen, window, cx)).detach();
    window
        .subscribe(preferences, cx, |preferences, _: &ThemeChanged, window, cx| {
            show(&preferences, window, cx)
        })
        .detach();
}

/// Opens the window where it was, on the conversation of `agent` or else on the one last open.
pub fn open(
    api: Api,
    agent: Option<String>,
    cx: &mut App,
) -> Task<Result<(AnyWindowHandle, Entity<PiCode>)>> {
    let place = Place::read(api.base(), cx);
    gpui_kit::open_window(place.window_options(cx), cx, move |window, cx| {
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
        commands::init(&store, cx);
        follow_theme(&store.read(cx).preferences.clone(), window, cx);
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
            show_error(error, window, cx);
        })
        .detach();
        cx.observe(&review, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&store, window, |_, _, Failed(error), window, cx| {
            show_error(error, window, cx);
        })
        .detach();
        // One that is new comes with its review, where there is room for both. The focus stays in the composer.
        cx.subscribe_in(&store, window, |this, _, Started(agent), window, cx| {
            if !is_narrow(window) {
                let review = this.store.read(cx).review.clone();
                review.update(cx, |review, cx| review.open_pane(agent, None, cx));
            }
        })
        .detach();
        cx.observe_window_bounds(window, |this, window, cx| this.show_question(window, cx)).detach();
        let mut notices = Notices::default();
        let mut title = String::new();
        cx.observe_in(&store, window, move |this, store, window, cx| {
            this.show_question(window, cx);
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
            pane: cx.new(|cx| ReviewPane::new(store.clone(), window, cx)),
            keyboard: cx.new(|cx| Keyboard::new(store.clone(), window, cx)),
            asking: None,
            _notifier: cx.new(|cx| Notifier::new(store.clone(), window, cx)),
            _place: cx.new(|cx| place.follow(&store, window, cx)),
            store,
        }
    }

    /// Closes the pane when the conversation it is in the place of asks something. It can be
    /// opened again meanwhile: what is reviewed may be what the question is about.
    fn show_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        let conversation = store.conversation.as_ref().filter(|_| is_narrow(window));
        let asking = conversation.and_then(|open| Some((open.agent_id.clone(), open.question()?)));
        if self.asking == asking {
            return;
        }
        self.asking = asking;
        if let Some((agent, _)) = &self.asking {
            store.review.clone().update(cx, |review, cx| review.close_pane(agent, cx));
        }
    }

    /// Whether the review pane is open beside the conversation or in its place. One that can't be read has
    /// its error there.
    fn shows_pane(&self, cx: &App) -> bool {
        let store = self.store.read(cx);
        let conversation = store.conversation.as_ref().filter(|conversation| conversation.error.is_none());
        conversation.is_some_and(|conversation| store.review.read(cx).of(&conversation.agent_id).pane_open)
    }

    fn render_main(&self, cx: &mut Context<Self>) -> Div {
        let store = self.store.read(cx);
        let main = v_flex().size_full();
        let muted = cx.theme().muted_foreground;
        let header = self.header.clone().cached(fixed().w_full().h(HEADER_HEIGHT));
        match &store.conversation {
            None => main.child(match &store.closed {
                Some(closed) => closed::render(closed, &self.store, cx),
                None => start_screen::render(&self.store, cx),
            }),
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
        }
    }
}

/// The style of a cached view. Every frame renders the window; a cached view is only rendered when it
/// changed, so typing in the composer renders neither the transcript nor the review, and a streamed answer
/// not the sidebar.
fn fixed() -> StyleRefinement {
    StyleRefinement::default().flex_none()
}

impl Render for PiCode {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panels = Panels::of(window, self.store.read(cx).sidebar_open, self.shows_pane(cx));
        cx.set_global(panels);
        let sidebar = self.sidebar.clone().cached(fixed().w(panels.sidebar).h_full());
        // A selection of text stays on the side it started on.
        let main = panels.main.map(|width| {
            let main = div().flex_none().w(width).h_full().child(self.render_main(cx));
            main.contain_text_selection("conversation")
        });
        let pane = panels.pane.map(|width| {
            let pane = self.pane.clone().cached(fixed().size_full());
            div().flex_none().w(width).h_full().child(pane).contain_text_selection("review")
        });
        h_flex()
            .size_full()
            .items_start()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            // Under all that is at the top, whatever is shown there.
            .child(title_bar(window, cx).absolute().top_0().left_0())
            .child(sidebar)
            .children(main)
            .children(pane)
            .child(self.keyboard.clone())
    }
}
