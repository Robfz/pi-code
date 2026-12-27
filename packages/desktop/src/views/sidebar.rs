//! The conversations: those that need the user, the other running ones, then all in groups of folders and
//! repositories, over the state of the connection. Closed (`Store::sidebar_open`), it is a strip with the
//! running ones.
//!
//! It is drawn when `OverviewChanged` tells, when another conversation is open, under the pointer, and when a
//! time in sight becomes another. A click is about the item that was drawn there: its element goes by what it is
//! (`Key`), not by its place, and gpui drops a click whose element isn't under the pointer when it ends.

mod labels;
mod row;
mod rows;
mod strip;

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::overview::{GroupKind, Item, Key};

use self::rows::{FADE, GAP, Rows, UNDER, height};
use super::clock::now_ms;
use super::look::{Look, MICRO, MICRO_LINE, STEP, STEP_LINE};
use super::title_bar::{buttons_end, title_bar};
use super::{HEADER_HEIGHT, delete_dialog, worktree_dialogs};
use crate::commands::{self, COMMANDS, Command};
use crate::format::relative_time;
use crate::store::{Connection, DeleteTarget, OverviewChanged, Store};

/// How often the times are looked at.
const TICK: Duration = Duration::from_secs(60);
const FOOTER: Pixels = px(68.);
/// On both sides of the list.
const LIST_INSET: Pixels = px(8.);
/// A round button.
const BUTTON: Pixels = px(36.);

pub struct Sidebar {
    store: Entity<Store>,
    rows: Rows,
    /// The agent of the open conversation.
    current: Option<String>,
    is_open: bool,
    /// Another conversation was opened, and has yet to be brought in sight.
    reveals_current: bool,
    /// The item that the keyboard went to last.
    focused: Option<Key>,
    /// It holds everything in here that takes the focus.
    focus: FocusHandle,
    /// Of the button that opens the sidebar or closes it.
    toggle: FocusHandle,
    strip_scroll: ScrollHandle,
    /// When the times were drawn (epoch ms).
    drawn_at: f64,
}

/// What a click asks the user about.
#[derive(Clone)]
enum Ask {
    /// Whether to delete the conversation with this title.
    Delete(DeleteTarget, SharedString),
    /// For a worktree in the repository at this path, with this name.
    NewWorktree(Arc<str>, SharedString),
    /// Whether to remove the worktree at this path, with this name.
    RemoveWorktree(Arc<str>, SharedString),
}

impl Ask {
    fn open(self, store: &Entity<Store>, window: &mut Window, cx: &mut App) {
        match self {
            Self::Delete(target, title) => delete_dialog::confirm(target, title, store, window, cx),
            Self::NewWorktree(repo, label) => {
                worktree_dialogs::open_new(repo.to_string(), label, store, window, cx);
            }
            Self::RemoveWorktree(path, label) => {
                worktree_dialogs::confirm_remove(path.to_string(), label, store, window, cx);
            }
        }
    }
}

struct Colors {
    look: Look,
    /// Behind the open conversation.
    current: Hsla,
}

impl Colors {
    fn of(cx: &App) -> Self {
        let look = Look::of(cx);
        let current = cx.theme().sidebar.blend(look.fill).blend(look.accent.opacity(0.14));
        Self { look, current }
    }
}

/// Whether the focus is in there and came with the keyboard.
fn is_focus_shown(focus: &FocusHandle, window: &Window, cx: &App) -> bool {
    window.last_input_was_keyboard() && focus.contains_focused(window, cx)
}

/// A button without a look but for the focus, to lay out a row or a label in. A click leaves the focus where it is.
fn opener(id: &'static str, name: impl Into<SharedString>, cx: &App) -> base::Button {
    let ring = cx.theme().ring;
    base::Button::new(id)
        .accessibility_label(name)
        .justify_start()
        .rounded(px(12.))
        .border_1()
        .border_color(transparent_black())
        .focus_visible(|button| button.border_color(ring))
        .on_any_mouse_down(|_, window, _| window.prevent_default())
}

/// An id that is the item's own.
fn element_id(item: &Item) -> SharedString {
    match item.key() {
        Key::Heading(section) => section.title().into(),
        Key::Group(GroupKind::Folder, path) => format!("folder:{path}").into(),
        Key::Group(GroupKind::Repository, path) => format!("repository:{path}").into(),
        Key::Checkout(repo, cwd) => format!("checkout:{repo}:{cwd}").into(),
        Key::Row(section, key) => format!("{}:{key}", section.map_or("In its group", |s| s.title())).into(),
    }
}

/// A round button that runs a command, with its key in the tooltip.
fn command_button(
    id: &'static str,
    icon: IconName,
    name: &'static str,
    command: Command,
    cx: &App,
) -> Button {
    let listing = COMMANDS.iter().find(|listing| listing.command == command);
    let tooltip = listing.map_or(name.into(), |listing| format!("{name} ({})", listing.shortcut().join(" ")));
    Button::new(id)
        .ghost()
        .size(BUTTON)
        .rounded(BUTTON / 2.)
        .text_color(cx.theme().muted_foreground)
        .icon(Icon::new(icon).size(px(18.)))
        .accessibility_label(name)
        .tooltip(tooltip)
        .on_click(move |_, window, cx| commands::run(command, window, cx))
}

impl Sidebar {
    pub fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&store, |this, _, _: &OverviewChanged, cx| this.refresh(cx)).detach();
        // The store tells of every streamed word too.
        cx.observe_in(&store, window, |this, store, window, cx| {
            let store = store.read(cx);
            let is_open = store.sidebar_open;
            let current = store.conversation.as_ref().map(|conversation| &conversation.agent_id);
            if this.current.as_ref() != current {
                this.current = current.cloned();
                this.reveals_current = this.current.is_some();
                this.refresh(cx);
            }
            if this.is_open != is_open {
                this.is_open = is_open;
                // What has the focus goes with the form that is left, but for this button.
                if this.focus.contains_focused(window, cx) {
                    this.toggle.focus(window, cx);
                }
                cx.notify();
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if this.update(cx, |this, cx| this.tick(cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
        let is_open = store.read(cx).sidebar_open;
        Self {
            store,
            rows: Rows::new(),
            current: None,
            is_open,
            reveals_current: false,
            focused: None,
            focus: cx.focus_handle(),
            toggle: cx.focus_handle(),
            strip_scroll: ScrollHandle::new(),
            drawn_at: 0.,
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let items = self.store.read(cx).overview().items(self.current.as_deref());
        self.rows.set(items, cx);
        cx.notify();
    }

    /// Draws the times again if one in sight is another by now.
    fn tick(&mut self, cx: &mut Context<Self>) {
        let now = now_ms();
        let is_other = |item: &Item| match item {
            Item::Row(item) => {
                let at = item.row.recency.at;
                relative_time(at, now) != relative_time(at, self.drawn_at)
            }
            _ => false,
        };
        let viewport = self.rows.list().viewport_bounds().size.height;
        if self.is_open && self.rows.in_sight(viewport).iter().any(is_other) {
            cx.notify();
        }
    }

    /// Scrolls to what was opened, or to where the keyboard went.
    fn follow(&mut self, viewport: Pixels, window: &Window, cx: &App) {
        if self.reveals_current {
            self.reveals_current = !self.rows.reveal_current(viewport);
        }
        let ix = is_focus_shown(&self.focus, window, cx).then(|| self.rows.focused(window, cx)).flatten();
        let focused = ix.and_then(|ix| Some(self.rows.items().get(ix)?.key()));
        if let Some(ix) = ix.filter(|_| self.focused != focused) {
            self.rows.reveal_focused(ix, viewport);
        }
        self.focused = focused;
    }

    fn render_item(&self, ix: usize, window: &Window, cx: &App) -> AnyElement {
        #[cfg(test)]
        super::renders::count(&super::renders::SIDEBAR_ROWS);
        let Some((item, focus)) = self.rows.get(ix) else { return Empty.into_any_element() };
        let (id, store) = (element_id(item), &self.store);
        let content = match item {
            Item::Heading(section) => {
                let heading = labels::heading(*section, cx).pl(labels::TITLES).test_support();
                div().pt(GAP).pb(UNDER).child(heading).into_any_element()
            }
            Item::Group(group) => labels::group(id, group, focus, store, window, cx),
            Item::Checkout(checkout) => labels::checkout(id, checkout, focus, store, window, cx),
            Item::Row(item) => row::render(id, item, focus, self.drawn_at, store, window, cx),
        };
        div().w_full().h(height(item)).child(content).into_any_element()
    }

    fn render_list(&self, cx: &mut Context<Self>) -> Div {
        let area = div().relative().flex_1().min_h_0();
        if self.rows.items().is_empty() {
            let text = match self.store.read(cx).connection {
                Connection::Connecting => "Loading…",
                Connection::Live | Connection::Reconnecting => "No conversations yet.",
            };
            let text =
                div().id("sidebar-state").role(Role::Label).aria_label(text).test_support().child(text);
            return area.p_5().text_sm().text_color(cx.theme().muted_foreground).child(text);
        }
        let this = cx.entity();
        let rows =
            list(self.rows.list().clone(), move |ix, window, cx| this.read(cx).render_item(ix, window, cx));
        let sidebar = cx.theme().sidebar;
        let fade =
            linear_gradient(180., linear_color_stop(sidebar.opacity(0.), 0.), linear_color_stop(sidebar, 1.));
        let list = div().id("conversations").role(Role::List).aria_label("Conversations").test_support();
        area.child(list.size_full().child(rows.size_full().px(LIST_INSET).pb(FADE)))
            .child(div().absolute().bottom_0().left_0().right_0().h(FADE).bg(fade))
    }

    /// The connection as a dot, and in words.
    fn connection(&self, cx: &App) -> (impl IntoElement + use<>, &'static str) {
        let theme = cx.theme();
        let (label, color) = match self.store.read(cx).connection {
            Connection::Connecting => ("Connecting", theme.border),
            Connection::Live => ("Connected", theme.muted_foreground),
            Connection::Reconnecting => ("Reconnecting", Look::of(cx).waiting),
        };
        let dot = h_flex()
            .id("connection")
            .role(Role::Status)
            .aria_label(label)
            .test_support()
            .size_4()
            .flex_none()
            .justify_center()
            .child(div().size_2().rounded_full().bg(color));
        (dot, label)
    }

    fn render_footer(&self, cx: &App) -> impl IntoElement {
        let look = Look::of(cx);
        let (dot, label) = self.connection(cx);
        let running = self.store.read(cx).overview().running.len();
        let agents = if running == 1 { "agent" } else { "agents" };
        let texts = v_flex()
            .flex_1()
            .min_w_0()
            .pl_2()
            .child(
                div()
                    .text_size(STEP)
                    .line_height(STEP_LINE)
                    .font_weight(FontWeight::MEDIUM)
                    .truncate()
                    .child(label),
            )
            .child(
                div()
                    .text_size(MICRO)
                    .line_height(MICRO_LINE)
                    .text_color(look.muted)
                    .truncate()
                    .child(format!("{running} {agents} running")),
            );
        let (settings, help) = (Command::Settings, Command::KeyboardShortcuts);
        h_flex()
            .flex_none()
            .h(FOOTER)
            .pl_4()
            .pr_3()
            .pb_2()
            .gap_1()
            .child(dot)
            .child(texts)
            .child(command_button("keyboard-shortcuts", IconName::Keyboard, "Keyboard shortcuts", help, cx))
            .child(command_button("settings", IconName::Settings, "Settings", settings, cx))
            .child(self.render_toggle("close-sidebar", IconName::PanelLeftClose, cx))
    }

    fn render_toggle(&self, id: &'static str, icon: IconName, cx: &App) -> Button {
        command_button(id, icon, "Toggle sidebar", Command::ToggleSidebar, cx).track_focus(&self.toggle)
    }

    fn render_new(cx: &App) -> Button {
        let name = "New conversation";
        command_button("new-conversation", IconName::SquarePen, name, Command::NewConversation, cx)
    }

    fn render_strip(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let overview = self.store.read(cx).overview();
        let (current, scroll) = (self.current.as_deref(), &self.strip_scroll);
        let running = strip::conversations(&overview.running, current, scroll, &self.store, window, cx);
        let (dot, label) = self.connection(cx);
        let dot =
            h_flex().id("connection-area").size(BUTTON).justify_center().child(dot).tooltip(
                move |window, cx| gpui_kit::component::tooltip::Tooltip::new(label).build(window, cx),
            );
        v_flex()
            .items_center()
            .children((!window.is_fullscreen()).then(|| title_bar(window, cx)))
            .child(
                h_flex()
                    .flex_none()
                    .when(window.is_fullscreen(), |el| el.pt_3())
                    .pb_1()
                    .child(self.render_toggle("open-sidebar", IconName::PanelLeftOpen, cx)),
            )
            .child(running)
            .child(v_flex().flex_none().items_center().gap_1().pb_2().child(dot).child(Self::render_new(cx)))
    }

    /// The heading of what is at the top of the list, and what goes for all of it.
    fn render_top(&self, viewport: Pixels, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        let heading = self.rows.section(viewport).map(|section| labels::heading(section, cx).test_support());
        title_bar(window, cx)
            .flex()
            .items_center()
            .gap_1()
            .pl(buttons_end(window).unwrap_or(LIST_INSET + labels::TITLES))
            .pr_3()
            .child(div().flex_1().children(heading))
            .child(command_button("search", IconName::Search, "Search", Command::SearchOrJump, cx))
            .child(Self::render_new(cx))
    }

    fn render_open(&self, viewport: Pixels, window: &mut Window, cx: &mut Context<Self>) -> Div {
        v_flex()
            .child(self.render_top(viewport, window, cx))
            .child(self.render_list(cx))
            .child(self.render_footer(cx))
    }
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        super::renders::count(&super::renders::SIDEBAR);
        self.drawn_at = now_ms();
        let content = if self.is_open {
            let viewport = window.viewport_size().height - HEADER_HEIGHT - FOOTER;
            self.follow(viewport, window, cx);
            self.render_open(viewport, window, cx)
        } else {
            self.render_strip(window, cx)
        };
        let theme = cx.theme();
        content
            .track_focus(&self.focus)
            // Between the controls, a click leaves the focus where it is too.
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .size_full()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.border)
    }
}
