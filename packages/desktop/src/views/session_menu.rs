//! The header's menu of what can be done to the open conversation's session.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{delete_dialog, session_dialogs};
use crate::review::Tab;
use crate::session_actions::SessionActions;
use crate::store::{DeleteTarget, Store};

/// The menu's button. Off while the conversation is asking.
pub fn session_menu(store: &Entity<Store>, asking: bool) -> impl IntoElement + use<> {
    let store = store.clone();
    Button::new("session-menu")
        .ghost()
        .small()
        .icon(IconName::EllipsisVertical)
        .tooltip("Session menu")
        .disabled(asking)
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, cx| build(menu, &store, cx))
}

/// With its key, which is the composer's: a menu item's own hint takes a binding that works anywhere.
fn stop_item(cx: &App) -> PopupMenuItem {
    PopupMenuItem::element(|_, cx| {
        h_flex()
            .flex_1()
            .justify_between()
            .text_color(cx.theme().danger)
            .child("Stop run")
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Esc"))
    })
    .accessibility_label("Stop run")
    .icon(Icon::new(IconName::Square).text_color(cx.theme().danger))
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
        let (store, cwd) = (store.clone(), agent.cwd.clone());
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            store.update(cx, |store, cx| store.start_in(&cwd, cx));
        }
    };
    let review = |tab: Tab| {
        let store = store.clone();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            store.update(cx, |store, cx| store.open_tab(tab, cx));
        }
    };
    // On its way to be closed or deleted.
    let (overview, state) = (store.read(cx).overview(), store.read(cx));
    let row = overview.row(&agent.id);
    let is_ending = row.is_some_and(|row| state.is_ending(row));
    let is_leaving = row.is_some_and(|row| state.is_leaving(row));
    // Nothing runs in a repository's container folder.
    let in_container = agent.layout.as_ref().is_some_and(|layout| layout.role == "container");
    menu.min_w(px(260.))
        .item(item("Review changes", IconName::GitCompare).on_click(review(Tab::Changes)))
        .item(item("Session tree", IconName::ListTree).on_click(review(Tab::Tree)))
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
                .disabled(in_container || state.is_being_removed(&agent.cwd))
                .on_click(start),
        )
        .separator()
        .when(agent.status == "exited", |menu| {
            let restart = item("Restart", IconName::RotateCcw).disabled(is_leaving);
            menu.item(restart.on_click(action(SessionActions::restart)))
        })
        .item(item("Close conversation", IconName::X).danger().disabled(is_ending).on_click(dialog(close)))
        .item(
            item("Delete conversation", IconName::Trash)
                .danger()
                .disabled(is_ending)
                .on_click(dialog(delete)),
        )
        .when(running, |menu| menu.separator().item(stop_item(cx).on_click(action(SessionActions::stop_run))))
}

/// Closes the open conversation, after asking when that loses something.
fn close(store: &Entity<Store>, window: &mut Window, cx: &mut App) {
    let Some(session) = store.read(cx).session() else { return };
    let actions = SessionActions { store: store.clone(), agent_id: session.agent.id.clone() };
    let running = session.live.run.active;
    let (agent, title) = (actions.agent_id.clone(), store.read(cx).title(&session.agent));
    session_dialogs::confirm_close(store, &agent, running, &title, window, cx, move |window, cx| {
        actions.close(window, cx).detach();
    });
}

/// Deletes the open conversation, after asking.
fn delete(store: &Entity<Store>, window: &mut Window, cx: &mut App) {
    let state = store.read(cx);
    let Some(agent) = state.open_agent() else { return };
    delete_dialog::confirm(DeleteTarget::agent(agent), state.title(agent), store, window, cx);
}
