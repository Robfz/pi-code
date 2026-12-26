//! The dialog that starts a conversation: the known projects by repository, and what is picked while the list
//! changes. `sessions.rs` has the paths that are typed.

use gpui_kit::Role;

use super::proxy::Proxy;
use super::session::{record_notifications, was_notified};
use super::sessions::{click, click_in_dialog, has_dialog};
use super::*;

/// The rows, and whether each is on.
fn options(cx: &mut VisualTestContext) -> Vec<(String, bool)> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        let options = window.find_all_by_role(Role::ListBoxOption);
        let option = |option: &gpui_kit::test::ElementSnapshot| {
            Some((option.label()?.to_owned(), option.disabled() != Some(true)))
        };
        options.iter().filter_map(option).collect()
    })
}

fn highlighted(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        let options = window.find_all_by_role(Role::ListBoxOption);
        options.iter().find(|option| option.selected() == Some(true))?.label().map(str::to_owned)
    })
}

fn open(cx: &mut VisualTestContext) {
    click(cx, "New conversation");
    wait(cx, |cx| shows(cx, "projects"));
}

fn is_open_in(store: &Store, cwd: &str) -> bool {
    store.session().is_some_and(|session| session.agent.cwd == cwd && session.is_ready())
}

#[gpui::test]
fn the_folders_of_a_repository_are_together(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    record_notifications(cx);
    open(cx);
    let on = |label: &str| (label.to_owned(), true);
    let off = |label: &str| (label.to_owned(), false);
    let layout =
        [off("p-1"), on("p-1/main"), on("p-1"), on("p-1/fix-parser"), on("p-1/docs"), off("p-1/gone")];
    assert_eq!(options(cx), [&layout[..], &[on("projects")]].concat());

    // Nothing starts in one that is gone.
    click(cx, "p-1/gone");
    assert!(has_dialog(cx) && store.read_with(cx, |store, _| store.opening().is_none()));
    assert!(proxy.requests("POST /api/agents").is_empty());

    // The container leads to the main checkout.
    let (main, container) =
        (&harness.titled("Plan the release").cwd, &harness.titled("Set up the repository").cwd);
    type_text(cx, "p-1");
    wait(cx, |cx| highlighted(cx).as_deref() == Some("p-1/main"));
    press(cx, "down");
    assert_eq!(highlighted(cx).as_deref(), Some("p-1"));
    press(cx, "enter");
    run_until(&store, cx, |store| is_open_in(store, main));
    let warning = format!("{container} is a repo's container folder; opening its main checkout, {main}");
    wait(cx, |cx| was_notified(cx, &warning) && !has_dialog(cx));
}

#[gpui::test]
fn a_repository_offers_a_new_worktree(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    open(cx);
    click_in_dialog(cx, "New worktree in p-1");
    wait(cx, |cx| shows(cx, "Create worktree"));
    // Left, the projects are there still.
    press(cx, "escape");
    wait(cx, |cx| !shows(cx, "Create worktree"));
    assert!(has_dialog(cx) && shows(cx, "p-1/main"));
    click_in_dialog(cx, "New worktree in p-1");
    wait(cx, |cx| shows(cx, "Create worktree"));
    type_text(cx, "new");
    press(cx, "enter");
    let made = format!("{}/new", harness.titled("Set up the repository").cwd);
    run_until(&store, cx, |store| is_open_in(store, &made));
    wait(cx, |cx| !has_dialog(cx));
}

#[gpui::test]
fn enter_picks_what_was_highlighted_when_the_folders_change(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    let folder = harness.titled("Set up the repository").cwd.clone();
    let main = format!("Start in {folder}/main");
    open(cx);
    type_text(cx, &format!("{folder}/"));
    wait(cx, |cx| shows(cx, "docs"));

    // It has another place in the folders that come.
    proxy.hold(Some("/api/fs/dirs"));
    type_text(cx, "ma");
    press(cx, "down down down");
    assert_eq!(highlighted(cx).as_deref(), Some("main"));
    proxy.hold(None);
    wait(cx, |cx| !shows(cx, "docs"));
    assert_eq!(highlighted(cx).as_deref(), Some("main"));
    press(cx, "enter");
    wait(cx, |cx| shows(cx, &main));

    // It is gone from them: nothing is picked in its place.
    press(cx, "cmd-a");
    type_text(cx, &format!("{folder}/"));
    wait(cx, |cx| shows(cx, "docs"));
    proxy.hold(Some("/api/fs/dirs"));
    type_text(cx, "ma");
    press(cx, "down");
    assert_eq!(highlighted(cx).as_deref(), Some("docs"));
    proxy.hold(None);
    wait(cx, |cx| !shows(cx, "docs"));
    assert_eq!(highlighted(cx), None);
    press(cx, "enter");
    assert!(shows(cx, &format!("Start in {folder}/ma")) && has_dialog(cx));
    assert!(store.read_with(cx, |store, _| store.opening().is_none()));
}

#[gpui::test]
fn what_is_picked_does_not_open_over_a_conversation_opened_since(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let proxy = Proxy::new(&harness);
    let fix = harness.titled("Fix the parser").id();
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    open(cx);
    proxy.hold(Some("POST /api/agents {"));
    press(cx, "enter enter");
    run_until(&store, cx, |store| store.opening().is_some());
    press(cx, "escape");
    select(&store, cx, fix);
    proxy.hold(None);
    run_until(&store, cx, |store| store.opening().is_none() && store.agents.len() == 3);
    assert!(store.read_with(cx, |store, _| store.is_open(fix)));
    assert_eq!(proxy.requests("POST /api/agents {").len(), 1);
}
