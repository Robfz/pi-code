//! The Files tab: a search over the files of the conversation's folder (`files/search.rs`), or the file that
//! is open (`files/viewer.rs`). What is typed and what is open are in the review's state, so they outlive the
//! tab.

mod moves;
mod search;
mod viewer;

use gpui_kit::*;

use self::search::Search;
use self::viewer::Viewer;
use super::TabView;
use crate::review::{Part, Review, ReviewChanged};
use crate::store::Store;
use crate::views::look::{Look, META};

pub struct Files {
    store: Entity<Store>,
    review: Entity<Review>,
    agent: String,
    /// Kept while a file is open, with what it found and the row that was picked.
    search: Entity<Search>,
    viewer: Option<Entity<Viewer>>,
    /// Whether the one shown is reading.
    is_busy: bool,
}

impl Files {
    pub fn new(store: Entity<Store>, agent: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let review = store.read(cx).review.clone();
        cx.subscribe_in(&review, window, |this, _, ReviewChanged { agent, part }, window, cx| {
            if this.agent == *agent && *part == Part::Files {
                this.follow(window, cx);
            }
        })
        .detach();
        let search = cx.new(|cx| Search::new(store.clone(), agent.clone(), window, cx));
        cx.observe(&search, |this, _, cx| this.sync_busy(cx)).detach();
        Self { store, review, agent, search, viewer: None, is_busy: false }
    }

    fn sync_busy(&mut self, cx: &mut Context<Self>) {
        self.is_busy = match &self.viewer {
            Some(viewer) => viewer.read(cx).is_busy(),
            None => self.search.read(cx).is_busy(),
        };
        cx.notify();
    }

    /// Shows the file that is open, or the search. Returns whether that is a file that wasn't shown, which
    /// is being read then.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(file) = self.review.read(cx).of(&self.agent).files.open.clone() else {
            self.search.update(cx, |search, cx| search.follow(window, cx));
            if self.viewer.take().is_some() {
                self.search.update(cx, |search, cx| {
                    search.focus(window, cx);
                    search.reload(window, cx);
                });
                self.sync_busy(cx);
            }
            return false;
        };
        if let Some(viewer) = self.viewer.as_ref().filter(|viewer| viewer.read(cx).is_of(&file)) {
            viewer.update(cx, |viewer, cx| viewer.go_to(file.target, window, cx));
            return false;
        }
        let (store, agent) = (self.store.clone(), self.agent.clone());
        let viewer = cx.new(|cx| Viewer::new(store, agent, file, window, cx));
        cx.observe(&viewer, |this, _, cx| this.sync_busy(cx)).detach();
        self.viewer = Some(viewer);
        self.sync_busy(cx);
        true
    }
}

impl TabView for Files {
    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.follow(window, cx) {
            return;
        }
        match &self.viewer {
            Some(viewer) => viewer.update(cx, |viewer, cx| viewer.reload(window, cx)),
            None => self.search.update(cx, |search, cx| search.reload(window, cx)),
        }
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.viewer {
            Some(viewer) => viewer.update(cx, |viewer, cx| viewer.reload(window, cx)),
            None => self.search.update(cx, |search, cx| search.refresh(window, cx)),
        }
    }

    fn is_busy(&self) -> bool {
        self.is_busy
    }

    fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.viewer.is_none() {
            self.search.update(cx, |search, cx| search.focus(window, cx));
        }
    }
}

impl Render for Files {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let shown = match &self.viewer {
            Some(viewer) => viewer.clone().into_any_element(),
            None => self.search.clone().into_any_element(),
        };
        div().size_full().child(shown)
    }
}

/// Why there is nothing to see, in the middle.
fn message(text: SharedString, cx: &App) -> AnyElement {
    div()
        .id("message")
        .test_support()
        .role(Role::Status)
        .aria_label(text.clone())
        .w_full()
        .px_6()
        .py(px(40.))
        .text_center()
        .text_size(META)
        .text_color(Look::of(cx).muted)
        .child(text)
        .into_any_element()
}
