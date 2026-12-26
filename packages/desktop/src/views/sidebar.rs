//! New conversation, over the list of every conversation and the state of the connection. Closed
//! (`Store::sidebar_open`), it is a strip.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::*;

use super::project_picker::ProjectPicker;
use super::session_list::SessionList;
use crate::commands::{self, Command};
use crate::store::{Connection, OverviewChanged, Store};

actions!(
    sidebar,
    [
        /// Moves the focus to the search over the conversations.
        SearchSessions
    ]
);

pub struct Sidebar {
    store: Entity<Store>,
    sessions: Entity<SessionList>,
}

impl Sidebar {
    pub fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&store, |_, _, _: &OverviewChanged, cx| cx.notify()).detach();
        let mut is_open = store.read(cx).sidebar_open;
        cx.observe(&store, move |_, store, cx| {
            if std::mem::replace(&mut is_open, store.read(cx).sidebar_open) != is_open {
                cx.notify();
            }
        })
        .detach();
        let sessions = cx.new(|cx| SessionList::new(store.clone(), window, cx));
        Self { store, sessions }
    }

    pub fn focus_search(&self, window: &mut Window, cx: &mut App) {
        self.sessions.update(cx, |sessions, cx| sessions.focus_search(window, cx));
    }

    /// What it is while it is closed.
    fn render_strip(&self, cx: &App) -> Div {
        let open = Button::new("open-sidebar")
            .ghost()
            .small()
            .icon(IconName::PanelLeftOpen)
            .tooltip("Toggle sidebar")
            .on_click(|_, window, cx| commands::run(Command::ToggleSidebar, window, cx));
        let theme = cx.theme();
        let strip = v_flex().size_full().bg(theme.sidebar).border_r_1().border_color(theme.border);
        strip.items_center().pt_3().child(open)
    }

    /// The connection, over how many agents run.
    fn render_footer(&self, cx: &App) -> impl IntoElement {
        let theme = cx.theme();
        let store = self.store.read(cx);
        let (label, color) = match store.connection {
            Connection::Connecting => ("Connecting", theme.border),
            Connection::Live => ("Connected", theme.muted_foreground),
            Connection::Reconnecting => ("Reconnecting", theme.warning),
        };
        let running = store.agents.values().filter(|agent| agent.status != "exited").count();
        let agents = if running == 1 { "agent" } else { "agents" };
        h_flex()
            .id("connection")
            .role(Role::Status)
            .aria_label(label)
            .test_support()
            .flex_none()
            .px_4()
            .py_3()
            .gap_2()
            .child(
                h_flex().size_4().flex_none().justify_center().child(div().size_2().rounded_full().bg(color)),
            )
            .child(
                v_flex().min_w_0().child(div().text_sm().font_weight(FontWeight::MEDIUM).child(label)).child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!("{running} {agents} running")),
                ),
            )
    }
}

impl Render for Sidebar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        super::renders::count(&super::renders::SIDEBAR);
        if !self.store.read(cx).sidebar_open {
            return self.render_strip(cx);
        }
        let sidebar = cx.theme().sidebar;
        // The list fades out over the footer.
        let fade = div().absolute().bottom_0().left_0().right_0().h_6().bg(linear_gradient(
            180.,
            linear_color_stop(sidebar.opacity(0.), 0.),
            linear_color_stop(sidebar, 1.),
        ));
        let new = ProjectPicker::button("new-conversation", self.store.clone()).w_full();
        v_flex()
            .size_full()
            .bg(sidebar)
            .border_r_1()
            .border_color(cx.theme().border)
            .child(h_flex().flex_none().px_2().pt_3().pb_2().child(new))
            .child(div().relative().flex_1().min_h_0().child(self.sessions.clone()).child(fade))
            .child(self.render_footer(cx))
    }
}
