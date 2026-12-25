//! The header's menu of what can be done to the open conversation's session.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{Sizable as _, WindowExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::session_dialogs;
use crate::session_actions::SessionActions;
use crate::store::Store;

pub struct SessionMenu {
    store: Entity<Store>,
}

impl SessionMenu {
    pub fn new(store: Entity<Store>) -> Self {
        Self { store }
    }
}

impl Render for SessionMenu {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let store = self.store.clone();
        Button::new("session-menu")
            .ghost()
            .small()
            .icon(IconName::EllipsisVertical)
            .tooltip("Session menu")
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, cx| build(menu, &store, cx))
    }
}

fn build(menu: PopupMenu, store: &Entity<Store>, cx: &App) -> PopupMenu {
    let Some(session) = store.read(cx).session() else { return menu };
    let agent = &session.agent;
    let (ready, running) = (session.is_ready(), session.live.run.active);
    let item = |label: &'static str, icon: IconName| PopupMenuItem::new(label).icon(icon);
    let dialog = |open: fn(&Entity<Store>, &mut Window, &mut App)| {
        let store = store.clone();
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| open(&store, window, cx)
    };
    let action = |run: fn(&SessionActions, &Window, &App) -> Task<bool>| {
        let actions = SessionActions { store: store.clone(), agent_id: agent.id.clone() };
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| run(&actions, window, cx).detach()
    };
    let start = {
        let actions = SessionActions { store: store.clone(), agent_id: agent.id.clone() };
        let cwd = agent.cwd.clone();
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            actions.start_conversation(&cwd, window, cx).detach();
        }
    };
    // Nothing runs in a repository's container folder.
    let in_container = agent.layout.as_ref().is_some_and(|layout| layout.role == "container");
    menu.min_w(px(260.))
        .item(item("Fork", IconName::GitFork).disabled(!ready).on_click(dialog(session_dialogs::open_fork)))
        .item(item("Clone", IconName::Copy).disabled(!ready).on_click(action(SessionActions::clone_session)))
        .item(
            item("Rename", IconName::PencilLine)
                .disabled(!ready)
                .on_click(dialog(session_dialogs::open_rename)),
        )
        .item(
            item("Compact", IconName::Shrink)
                .disabled(!ready)
                .on_click(dialog(session_dialogs::open_compact)),
        )
        .item(
            item("New conversation in this folder", IconName::SquarePen)
                .disabled(in_container)
                .on_click(start),
        )
        .separator()
        .when(agent.status == "exited", |menu| {
            menu.item(item("Restart", IconName::RotateCcw).on_click(action(SessionActions::restart)))
        })
        .item(item("Close conversation", IconName::X).danger().on_click(dialog(close)))
        .when(running, |menu| {
            menu.separator()
                .item(item("Stop run", IconName::Square).danger().on_click(action(SessionActions::stop_run)))
        })
}

/// Closes the open conversation, after asking when that stops a run.
fn close(store: &Entity<Store>, window: &mut Window, cx: &mut App) {
    let Some(session) = store.read(cx).session() else { return };
    let actions = SessionActions { store: store.clone(), agent_id: session.agent.id.clone() };
    if !session.live.run.active {
        actions.close(window, cx).detach();
        return;
    }
    let title = format!("Close {}?", store.read(cx).title(&session.agent));
    window.open_alert_dialog(cx, move |dialog, _, _| {
        let actions = actions.clone();
        dialog
            .title(title.clone())
            .description("Its run stops. The session stays in the session list.")
            .confirm()
            .ok_text("Close")
            .ok_variant(ButtonVariant::Danger)
            .on_ok(move |_, window, cx| {
                actions.close(window, cx).detach();
                true
            })
    });
}
