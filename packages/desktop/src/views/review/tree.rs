//! The Tree tab: the branches of the conversation's session, to go to an entry or to fork from it. A port of
//! `packages/web/src/features/tree/tree-view.tsx`; `tree/go_here.rs` has its dialog and `tree/row.rs` draws a row.
//!
//! The tree is made anew only when the session's entries or its leaf changed, and only once it is to be drawn: a
//! streamed word changes nothing here. The rows in sight stay in place, and the row picked is an entry, whatever
//! place that has.

mod go_here;
mod row;

use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::v_flex;
use gpui_kit::*;
use pi_code_client::format::relative_time;
use pi_code_client::tree::{RowKind, SessionTree};

use self::go_here::{Blocked, Target, close_narrow_pane};
use self::row::ROW;
use super::states::EmptyState;
use super::{TabView, leave};
use crate::review::{Part, Review, ReviewChanged};
use crate::session_actions::SessionActions;
use crate::store::{Store, TranscriptChanged};
use crate::views::clock::now_ms;
use crate::views::look::{Look, MICRO, MICRO_LINE};
use crate::visible::visible;

/// Above the first row and under the last.
const PADDING: Pixels = px(8.);
/// How often the relative times are looked at.
const TICK: Duration = Duration::from_secs(60);

pub struct Tree {
    store: Entity<Store>,
    review: Entity<Review>,
    agent: String,
    tree: SessionTree,
    /// Whether the session has another tree since that one was made.
    is_stale: bool,
    /// The rows of the tree that no collapsed branch point hides.
    shown: Vec<usize>,
    /// The entry whose row the user picked. While that isn't shown, another row is selected.
    picked: Option<String>,
    /// The place of the selected row among those shown.
    selected: Option<usize>,
    /// How to scroll to the selected row at the next frame.
    reveal: Option<ScrollStrategy>,
    list: UniformListScrollHandle,
    focus: FocusHandle,
    blocked: Option<Blocked>,
    is_forking: bool,
    /// The times in sight, as last drawn.
    times: Vec<(i64, String)>,
}

impl Tree {
    pub fn new(store: Entity<Store>, agent: String, _: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&store, |this, _, _: &TranscriptChanged, cx| {
            this.is_stale = true;
            cx.notify();
        })
        .detach();
        // The store changes with every streamed word, what is off here doesn't.
        cx.observe(&store, |this, store, cx| {
            let blocked = Blocked::of(store.read(cx));
            if this.blocked != blocked {
                this.blocked = blocked;
                cx.notify();
            }
        })
        .detach();
        let review = store.read(cx).review.clone();
        cx.subscribe(&review, |this, _, ReviewChanged { agent, part }, cx| {
            if *agent == this.agent && *part == Part::Tree {
                this.arrange(|_| (), cx);
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if this.update(cx, Self::refresh_times).is_err() {
                    return;
                }
            }
        })
        .detach();
        Self {
            blocked: Blocked::of(store.read(cx)),
            store,
            review,
            agent,
            tree: SessionTree::default(),
            is_stale: true,
            shown: Vec::new(),
            picked: None,
            selected: None,
            reveal: Some(ScrollStrategy::Center),
            list: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            is_forking: false,
            times: Vec::new(),
        }
    }

    /// Brings the tree up to the session.
    fn sync(&mut self, cx: &mut Context<Self>) {
        let store = self.store.clone();
        let Some(session) = store.read(cx).session().filter(|_| self.is_stale) else { return };
        #[cfg(test)]
        crate::views::renders::count(&crate::views::renders::TREES);
        self.is_stale = false;
        let tree = SessionTree::new(&session.transcript.entries, session.transcript.leaf_id.as_deref());
        self.arrange(|this| this.tree = tree, cx);
    }

    /// Finds which rows are shown after a `change`. The first of those in sight that is still there stays in its
    /// place.
    fn arrange(&mut self, change: impl FnOnce(&mut Self), cx: &mut Context<Self>) {
        let list = self.list.0.borrow().base_handle.clone();
        let (offset, height) = (list.offset(), list.bounds().size.height);
        let is_scrolled = offset.y < px(0.);
        let top = ((-offset.y - PADDING) / ROW).max(0.) as usize;
        let in_sight = self.shown.iter().enumerate().skip(top).take((height / ROW) as usize + 1);
        let in_sight: Vec<(usize, String)> = in_sight
            .filter(|_| is_scrolled)
            .map(|(at, ix)| (at, self.tree.rows()[*ix].id().into()))
            .collect();

        change(self);
        let collapsed = &self.review.read(cx).of(&self.agent).collapsed;
        self.shown = self.tree.shown(|entry| collapsed.contains(entry));
        self.select();
        let moved = in_sight.iter().find_map(|(was, entry)| Some((*was, self.place_of(entry)?)));
        if let Some((was, is)) = moved {
            list.set_offset(point(offset.x, offset.y + ROW * (was as f32 - is as f32)));
        }
        cx.notify();
    }

    /// The place among the rows shown of an entry's row.
    fn place_of(&self, entry: &str) -> Option<usize> {
        self.shown.iter().position(|ix| self.tree.rows()[*ix].id() == entry)
    }

    /// Selects the row picked, or while that isn't shown the last one shown on the way to the leaf.
    fn select(&mut self) {
        let picked = self.picked.as_ref().and_then(|entry| self.place_of(entry));
        let nearest = || self.shown.iter().rposition(|ix| self.tree.rows()[*ix].on_path);
        self.selected = picked.or_else(nearest).or((!self.shown.is_empty()).then_some(0));
    }

    fn pick(&mut self, entry: &str, cx: &mut Context<Self>) {
        self.picked = Some(entry.to_owned());
        self.select();
        cx.notify();
    }

    /// Picks the row at a place among those shown, if there is one, and scrolls to it.
    fn go_to(&mut self, place: Option<usize>, cx: &mut Context<Self>) {
        let Some(ix) = place.and_then(|place| self.shown.get(place)) else { return };
        let entry = self.tree.rows()[*ix].id().to_owned();
        self.pick(&entry, cx);
        self.reveal = Some(ScrollStrategy::Nearest);
    }

    fn is_collapsed(&self, entry: &str, cx: &App) -> bool {
        self.review.read(cx).of(&self.agent).collapsed.contains(entry)
    }

    fn toggle(&mut self, entry: &str, cx: &mut Context<Self>) {
        self.pick(entry, cx);
        self.review.update(cx, |review, cx| review.toggle_branches(&self.agent, entry, cx));
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Holding it doesn't leave: in the composer it stops the run.
        if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() && !event.is_held {
            leave(&self.store, &self.agent, window, cx);
            return cx.stop_propagation();
        }
        // Keys pressed on a row's buttons are theirs.
        if !self.focus.is_focused(window) || event.keystroke.modifiers.modified() {
            return;
        }
        self.sync(cx);
        let Some(at) = self.selected else { return };
        let ix = self.shown[at];
        let row = &self.tree.rows()[ix];
        let (entry, is_branch_point) = (row.id().to_owned(), row.is_branch_point());
        let is_open = is_branch_point && !self.is_collapsed(&entry, cx);
        match event.keystroke.key.as_str() {
            "down" => self.go_to(Some(at + 1), cx),
            "up" => self.go_to(at.checked_sub(1), cx),
            "home" => self.go_to(Some(0), cx),
            "end" => self.go_to(self.shown.len().checked_sub(1), cx),
            "right" if is_branch_point && !is_open => self.toggle(&entry, cx),
            "right" => self.go_to(Some(at + 1), cx),
            "left" if is_open => self.toggle(&entry, cx),
            "left" => {
                let from = self.tree.branch_point(ix);
                self.go_to(from.and_then(|from| self.shown.binary_search(&from).ok()), cx);
            }
            "enter" => self.go_here(&entry, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Whether nothing can be done with the entries.
    fn is_off(&self) -> bool {
        self.blocked.is_some() || self.is_forking
    }

    /// The row of an entry, whether it is shown or not.
    fn row_of(&self, entry: &str) -> Option<usize> {
        self.tree.rows().iter().position(|row| row.id() == entry)
    }

    /// Asks whether to go to the entry, unless the session is there.
    fn go_here(&mut self, entry: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.pick(entry, cx);
        let Some(ix) = self.row_of(entry).filter(|ix| !self.is_off() && self.tree.current() != Some(*ix))
        else {
            return;
        };
        let target = Target {
            agent: self.agent.clone(),
            session: self.store.read(cx).session_file(&self.agent).map(str::to_owned),
            entry: entry.to_owned(),
            text: visible(self.tree.rows()[ix].text().to_owned()),
        };
        go_here::open(&self.store, target, window, cx);
    }

    /// Moves the conversation to a new session that ends before the user message.
    fn fork(&mut self, entry: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.pick(entry, cx);
        let is_user = self.row_of(entry).is_some_and(|ix| self.tree.rows()[ix].kind == RowKind::User);
        if self.is_off() || !is_user {
            return;
        }
        self.is_forking = true;
        let actions = SessionActions { store: self.store.clone(), agent_id: self.agent.clone() };
        let fork = actions.fork(entry, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let forked = fork.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.is_forking = false;
                if forked {
                    close_narrow_pane(&this.review, &this.agent, window, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Draws again if a time in sight reads otherwise by now.
    fn refresh_times(&mut self, cx: &mut Context<Self>) {
        let now = now_ms();
        if self.times.iter().any(|(at, shown)| relative_time(*at, now) != *shown) {
            cx.notify();
        }
    }

    fn render_rows(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let rows = cx.processor(|this, places: std::ops::Range<usize>, window: &mut Window, cx| {
            this.times.clear();
            let skipped = this.skipped_columns(places.clone(), cx);
            places.map(|place| this.render_row(place, skipped, window, cx)).collect::<Vec<_>>()
        });
        let list = uniform_list("rows", self.shown.len(), rows).track_scroll(&self.list);
        div()
            .id("session-tree")
            .test_support()
            .role(Role::Tree)
            .aria_label("Session tree")
            .track_focus(&self.focus)
            .tab_stop(true)
            .on_key_down(cx.listener(Self::on_key_down))
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(list.size_full().py(PADDING))
            .vertical_scrollbar(&self.list)
    }
}

/// Says why nothing can be done with the entries.
fn render_notice(text: &'static str, cx: &App) -> impl IntoElement + use<> {
    let look = Look::of(cx);
    div()
        .id("tree-off")
        .test_support()
        .role(Role::Status)
        .aria_label(text)
        .flex_none()
        .w_full()
        .px_4()
        .py_2()
        .border_b_1()
        .border_color(look.hairline)
        .bg(look.fill)
        .text_size(MICRO)
        .line_height(MICRO_LINE)
        .text_color(look.muted)
        .child(text)
}

impl TabView for Tree {
    /// What it shows is in the store: `TranscriptChanged` says when that is another tree.
    fn reload(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    /// The arrow keys go through the rows.
    fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
    }

    fn is_busy(&self) -> bool {
        false
    }
}

impl Render for Tree {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        crate::views::renders::count(&crate::views::renders::TREE);
        self.sync(cx);
        let Some(selected) = self.selected else {
            return EmptyState::new(IconName::ListTree, "No messages yet").into_any_element();
        };
        match self.reveal.take() {
            Some(ScrollStrategy::Center) => self.list.scroll_to_item_strict(selected, ScrollStrategy::Center),
            Some(strategy) => self.list.scroll_to_item(selected, strategy),
            None => {}
        }
        let notice = self.blocked.filter(|blocked| *blocked == Blocked::Running);
        v_flex()
            .size_full()
            .children(notice.map(|blocked| render_notice(blocked.reason(), cx)))
            .child(self.render_rows(cx))
            .into_any_element()
    }
}
