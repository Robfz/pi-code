//! The review pane, beside the conversation: a tab for what changed in its folder, one for its files, one for
//! the session's tree, and one for each of its pull requests.
//!
//! The pane has the header and says which tab is shown. A tab is an entity in a file of its own
//! (`TabView`), made when it is first shown and kept while the conversation is open: its place and what is
//! closed in it are lost with it. The pane tells a tab when to read again what it shows: files may have
//! changed whenever the store says `ReviewStale`.

mod changes;
mod file_row;
mod files;
mod pr;
pub mod references;
pub mod stack;
mod states;
mod tree;

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::{Scrollbar, ScrollbarAxis, Tab as TabButton, Tabs};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::protocol::PrAttachment;

use self::changes::Changes;
use self::files::Files;
use self::pr::PrTab;
use self::tree::Tree;
use super::look::{Look, META};
use super::panels::is_narrow;
use super::{HEADER_HEIGHT, show_error};
use crate::preferences::{DiffFontChanged, Preferences};
use crate::review::{Part, Review, ReviewChanged, SearchAsked, Tab};
use crate::store::{PrsChanged, ReviewStale, Store, Switched};
use crate::visible::{visible, visible_lines};

const TAB: Pixels = px(32.);

/// What the pane asks of a tab. It fills the room under the header, and scrolls on its own.
trait TabView: Render + Sized {
    /// Reads what the tab shows, or reads it again, as it may have changed. Called when the tab is first
    /// shown, and then once for all that may have changed since the last time, not before it is shown again.
    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>);

    /// What the Refresh button does.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reload(window, cx);
    }

    /// Gives the focus to what takes keys, if there is anything. Called when the user picks the tab.
    fn focus(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    /// Whether it is reading what it shows. The tab notifies when that changes, which draws the header too.
    /// Nothing in a tab moves meanwhile: that would draw the window for as long as it takes.
    fn is_busy(&self) -> bool;
}

/// Gives the focus back to the composer, which in a narrow window the pane is in the place of.
fn leave(store: &Entity<Store>, agent: &str, window: &mut Window, cx: &mut App) {
    if is_narrow(window) {
        let review = store.read(cx).review.clone();
        review.update(cx, |review, cx| review.close_pane(agent, cx));
    } else {
        // The dock gives it to the composer, or to the question in its place.
        window.blur(cx);
    }
}

type Action = Box<dyn Fn(&mut Window, &mut App)>;

/// A tab, whichever it is.
struct OpenTab {
    tab: Tab,
    view: AnyView,
    /// Whether what it shows may have changed since it was last read.
    is_stale: bool,
    /// Whether it is reading because the Refresh button was pressed. What it reads on its own, as after every
    /// run, leaves the button as it is.
    is_refreshing: bool,
    reload: Action,
    refresh: Action,
    focus: Action,
    is_busy: Box<dyn Fn(&App) -> bool>,
}

impl OpenTab {
    fn new<T: TabView>(tab: Tab, view: Entity<T>) -> Self {
        let [reload, refresh, focus, busy] = [view.clone(), view.clone(), view.clone(), view.clone()];
        Self {
            tab,
            view: view.into(),
            is_stale: true,
            is_refreshing: false,
            reload: Box::new(move |window, cx| reload.update(cx, |tab, cx| tab.reload(window, cx))),
            refresh: Box::new(move |window, cx| refresh.update(cx, |tab, cx| tab.refresh(window, cx))),
            focus: Box::new(move |window, cx| focus.update(cx, |tab, cx| tab.focus(window, cx))),
            is_busy: Box::new(move |cx| busy.read(cx).is_busy()),
        }
    }
}

pub struct ReviewPane {
    store: Entity<Store>,
    review: Entity<Review>,
    preferences: Entity<Preferences>,
    /// The conversation whose tabs these are.
    agent: Option<String>,
    tabs: Vec<OpenTab>,
    /// The tab last scrolled to in the header, its place there, and the width of the window by then.
    revealed: Option<(Tab, usize, Pixels)>,
    strip: ScrollHandle,
    /// The pull requests being closed, by agent and number.
    closing: Vec<(String, u32)>,
}

impl ReviewPane {
    pub fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let review = store.read(cx).review.clone();
        cx.subscribe_in(&store, window, |this, _, _: &Switched, window, cx| this.sync(window, cx)).detach();
        cx.subscribe_in(&store, window, |this, _, _: &PrsChanged, window, cx| {
            this.set_stale(|tab| matches!(tab, Tab::Pr(_)));
            this.sync(window, cx);
        })
        .detach();
        cx.subscribe_in(&store, window, |this, _, ReviewStale { agent }, window, cx| {
            if this.agent.as_ref() == Some(agent) {
                this.set_stale(|_| true);
            }
            // What git says may have made it a repository, or not one.
            this.sync(window, cx);
        })
        .detach();
        cx.subscribe_in(&review, window, |this, _, ReviewChanged { agent, part }, window, cx| {
            if this.agent.as_ref() == Some(agent) && *part == Part::Pane {
                this.sync(window, cx);
            }
        })
        .detach();
        cx.subscribe_in(&review, window, |this, _, SearchAsked { agent }, window, cx| {
            if this.agent.as_ref() == Some(agent) {
                this.pick_tab(Tab::Files, window, cx);
            }
        })
        .detach();
        let preferences = store.read(cx).preferences.clone();
        cx.subscribe(&preferences, |_, _, _: &DiffFontChanged, cx| cx.notify()).detach();
        let mut this = Self {
            store,
            review,
            preferences,
            agent: None,
            tabs: Vec::new(),
            revealed: None,
            strip: ScrollHandle::new(),
            closing: Vec::new(),
        };
        this.sync(window, cx);
        this
    }

    fn set_stale(&mut self, is_stale: impl Fn(Tab) -> bool) {
        for tab in &mut self.tabs {
            tab.is_stale |= is_stale(tab.tab);
        }
    }

    /// The tab to show.
    fn tab(&self, cx: &App) -> Tab {
        let Some(agent) = &self.agent else { return Tab::default() };
        let store = self.store.read(cx);
        self.review.read(cx).of(agent).tab_of(store.open_prs(), store.in_repository())
    }

    /// Follows the conversation that is open and the tab it is on, and has the tabs read what they show.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let store = self.store.read(cx);
        let agent = store.conversation.as_ref().map(|conversation| conversation.agent_id.clone());
        if self.agent != agent {
            self.tabs.clear();
            self.revealed = None;
            self.agent = agent;
        }
        let is_open = |number| store.open_prs().iter().any(|pr| pr.number == number);
        self.tabs.retain(|tab| !matches!(tab.tab, Tab::Pr(number) if !is_open(number)));
        // Until the snapshot is there, the folder's files are asked for as soon as it is.
        let is_ready = store.session().is_some();
        let Some(agent) = self.agent.clone().filter(|_| is_ready) else { return };
        if !self.review.read(cx).of(&agent).pane_open {
            return;
        }
        let tab = self.tab(cx);
        self.read_if_stale(&agent, tab, window, cx);
        // The header of the conversation has the count of the changed files, whichever tab is shown.
        if tab != Tab::Changes && self.store.read(cx).in_repository() {
            self.read_if_stale(&agent, Tab::Changes, window, cx);
        }
    }

    /// Has a tab read what it shows, unless that is up to date. Makes it if it isn't there yet.
    fn read_if_stale(&mut self, agent: &str, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        let ix = match self.tabs.iter().position(|open| open.tab == tab) {
            Some(ix) => ix,
            None => {
                let Some(open) = self.make(agent, tab, window, cx) else { return };
                self.tabs.push(open);
                self.tabs.len() - 1
            }
        };
        if std::mem::take(&mut self.tabs[ix].is_stale) {
            (self.tabs[ix].reload)(window, cx);
        }
    }

    /// None for a pull request that is being opened.
    fn make(&self, agent: &str, tab: Tab, window: &mut Window, cx: &mut Context<Self>) -> Option<OpenTab> {
        let (store, agent) = (self.store.clone(), agent.to_owned());
        Some(match tab {
            Tab::Changes => OpenTab::new(tab, cx.new(|cx| Changes::new(store, agent, window, cx))),
            Tab::Files => OpenTab::new(tab, cx.new(|cx| Files::new(store, agent, window, cx))),
            Tab::Tree => OpenTab::new(tab, cx.new(|cx| Tree::new(store, agent, window, cx))),
            Tab::Pr(number) => {
                store.read(cx).open_prs().iter().find(|pr| pr.number == number)?;
                OpenTab::new(tab, cx.new(|cx| PrTab::new(store, agent, number, window, cx)))
            }
        })
    }

    /// Shows the tab that the user picked, with the focus in it if it takes keys.
    fn pick_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        let Some(agent) = &self.agent else { return };
        self.review.update(cx, |review, cx| review.set_tab(agent, tab, cx));
        // The tab is made here if it is shown for the first time.
        self.sync(window, cx);
        if let Some(open) = self.tabs.iter().find(|open| open.tab == tab) {
            (open.focus)(window, cx);
        }
    }

    /// Closes a pull request, whose tab goes once it is.
    fn close_pr(&mut self, number: u32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(agent) = self.agent.clone() else { return };
        self.closing.push((agent.clone(), number));
        cx.notify();
        let request = self.store.read(cx).api.close_pr(&agent, number);
        cx.spawn_in(window, async move |this, cx| {
            let result = request.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.closing.retain(|closing| *closing != (agent.clone(), number));
                cx.notify();
                match result {
                    Ok(()) => {
                        this.review.update(cx, |review, cx| review.leave_tab(&agent, Tab::Pr(number), cx));
                    }
                    Err(error) => {
                        let failure = visible_lines(&format!("Couldn't close #{number}: {error}"));
                        show_error(failure, window, cx);
                    }
                }
            });
        })
        .detach();
    }

    fn render_tab(&self, tab: Tab, is_shown: bool, cx: &mut Context<Self>) -> AnyElement {
        let look = Look::of(cx);
        let pill = |tab: Stateful<Div>| {
            tab.flex_none()
                .rounded_full()
                .when(is_shown, |tab| tab.bg(look.raised).shadow_sm())
                .text_color(if is_shown { look.foreground } else { look.muted })
        };
        let id: SharedString = format!("tab-{tab:?}").into();
        let button = TabButton::new(id.clone())
            .selected(is_shown)
            .h(TAB)
            .rounded_full()
            .text_size(META)
            .border_1()
            .border_color(transparent_black())
            .focus_visible(|tab| tab.border_color(cx.theme().ring))
            .on_click(cx.listener(move |this, _, window, cx| this.pick_tab(tab, window, cx)));
        let (label, is_off) = match tab {
            Tab::Changes => ("Changes", !self.store.read(cx).in_repository()),
            Tab::Files => ("Files", false),
            Tab::Tree => ("Tree", false),
            Tab::Pr(number) => return self.render_pr_tab(number, pill(div().id(id)), button, cx),
        };
        let button = button
            .accessibility_label(label)
            .px_3()
            .child(label)
            .disabled(is_off)
            .when(is_off, |tab| {
                let why = |window: &mut Window, cx: &mut App| {
                    Tooltip::new("Not a git repository").build(window, cx)
                };
                tab.opacity(0.5).tooltip(why)
            })
            .when(!is_off && !is_shown, |tab| tab.hover(|tab| tab.text_color(look.foreground)));
        pill(div().id(SharedString::from(format!("{id}-pill")))).child(button).into_any_element()
    }

    /// `#N` in the colour of its state, with a button that closes it.
    fn render_pr_tab(
        &self,
        number: u32,
        pill: Stateful<Div>,
        button: TabButton,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = Look::of(cx);
        let pr = self.store.read(cx).open_prs().iter().find(|pr| pr.number == number);
        let title = pr.map(|pr: &PrAttachment| visible(pr.title.clone()));
        let is_closing = self
            .closing
            .iter()
            .any(|(agent, closing)| self.agent.as_ref() == Some(agent) && *closing == number);
        let button = button
            .accessibility_label(format!("#{number}"))
            .pl_3()
            .pr_1()
            .gap_1()
            .font_family(look.mono_font.clone())
            .when_some(pr, |tab, pr| tab.text_color(look.pr_state(pr.state)))
            .child(format!("#{number}"))
            .when(pr.is_none(), |tab| tab.child(Icon::new(IconName::Ellipsis).xsmall()))
            .when_some(title, |tab, title| {
                tab.tooltip(move |window, cx| Tooltip::new(title.clone()).build(window, cx))
            });
        let close = Button::new(("close-pr", number as usize))
            .ghost()
            .xsmall()
            .rounded(px(12.))
            .icon(IconName::X)
            .accessibility_label(format!("Close #{number}"))
            .disabled(is_closing)
            .on_click(cx.listener(move |this, _, window, cx| this.close_pr(number, window, cx)));
        pill.flex().items_center().pr_1p5().child(button).child(close).into_any_element()
    }

    /// Makes the text of diffs larger or smaller.
    fn font_button(&self, larger: bool, cx: &mut Context<Self>) -> Button {
        let preferences = self.preferences.read(cx);
        let (id, icon, label) = match larger {
            true => ("larger-diff-text", IconName::AArrowUp, "Larger diff text"),
            false => ("smaller-diff-text", IconName::AArrowDown, "Smaller diff text"),
        };
        Button::new(id)
            .ghost()
            .small()
            .icon(icon)
            .accessibility_label(label)
            .tooltip(format!("{label} ({}px)", f32::from(preferences.diff_font_size())))
            .disabled(!preferences.can_step_diff_font(larger))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.preferences.update(cx, |preferences, cx| preferences.step_diff_font(larger, cx));
            }))
    }

    /// Brings the tab shown into sight when it becomes another one, moves among the others or has less room.
    fn reveal(&mut self, shown: Tab, tabs: &[Tab], window: &Window) {
        let place = tabs.iter().position(|tab| *tab == shown);
        let place = place.map(|ix| (shown, ix, window.viewport_size().width));
        if let Some((_, ix, _)) = place.filter(|_| self.revealed != place) {
            self.strip.scroll_to_item(ix);
        }
        self.revealed = place;
    }

    fn render_header(&mut self, shown: Tab, window: &Window, cx: &mut Context<Self>) -> Div {
        let tabs = match &self.agent {
            Some(agent) => self.review.read(cx).of(agent).tabs(self.store.read(cx).open_prs()),
            None => Vec::new(),
        };
        self.reveal(shown, &tabs, window);
        let open = self.tabs.iter_mut().find(|tab| tab.tab == shown);
        let is_busy = open.as_ref().is_none_or(|tab| (tab.is_busy)(cx));
        #[cfg(test)]
        super::renders::READING.set(is_busy);
        let can_refresh = open.is_some_and(|tab| {
            tab.is_refreshing &= is_busy;
            !tab.is_refreshing
        });
        let look = Look::of(cx);
        let tabs: Vec<_> = tabs.into_iter().map(|tab| self.render_tab(tab, tab == shown, cx)).collect();
        let strip = Tabs::new("review-tabs")
            .flex()
            .gap_0p5()
            .min_w_0()
            .py_1()
            .overflow_x_scroll()
            .track_scroll(&self.strip)
            .children(tabs);
        // A tab that the arrow keys lead to comes into sight.
        let strip =
            Scrollbar::bind_scroll_parent(strip, Rc::new(self.strip.clone()), ScrollbarAxis::Horizontal);
        // What scrolls is cut off at a straight edge, so that is where the round one ends.
        let strip = h_flex().max_w_full().px_1().rounded_full().bg(look.chip).child(strip);
        let refresh = Button::new("refresh-review")
            .ghost()
            .small()
            .icon(IconName::RefreshCw)
            .tooltip("Refresh")
            .disabled(!can_refresh)
            .on_click(cx.listener(move |this, _, window, cx| {
                if let Some(tab) = this.tabs.iter_mut().find(|tab| tab.tab == shown) {
                    tab.is_refreshing = true;
                    (tab.refresh)(window, cx);
                    cx.notify();
                }
            }));
        let close =
            Button::new("close-pane").ghost().small().icon(IconName::X).tooltip("Close pane").on_click(
                cx.listener(|this, _, _, cx| {
                    if let Some(agent) = &this.agent {
                        this.review.update(cx, |review, cx| review.close_pane(agent, cx));
                    }
                }),
            );
        h_flex()
            .flex_none()
            .h(HEADER_HEIGHT)
            .pl_4()
            .pr_3()
            .gap_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(h_flex().flex_1().min_w_0().pr_1().child(strip))
            // The tree has no diffs, and follows the session on its own.
            .when(shown != Tab::Tree, |header| {
                header.child(self.font_button(false, cx)).child(self.font_button(true, cx)).child(refresh)
            })
            .child(close)
    }
}

impl Render for ReviewPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        super::renders::count(&super::renders::REVIEW);
        let shown = self.tab(cx);
        let view = self.tabs.iter().find(|tab| tab.tab == shown).map(|tab| tab.view.clone());
        let body = match view {
            Some(view) => view.into_any_element(),
            None if matches!(shown, Tab::Pr(_)) => pr::opening(cx),
            // The conversation's snapshot is on its way.
            None => states::loading(cx),
        };
        v_flex()
            .id("review-pane")
            .test_support()
            .role(Role::Complementary)
            .aria_label("Review")
            .size_full()
            // The sidebar has its own edge.
            .when(!is_narrow(window), |pane| pane.border_l_1())
            .border_color(cx.theme().border)
            .bg(Look::of(cx).side)
            .child(self.render_header(shown, window, cx))
            .child(div().flex_1().min_h_0().w_full().child(body))
    }
}
