//! A new conversation comes with its review beside it, as on the web. One that goes on doesn't.

use futures_lite::future::block_on;
use gpui_kit::component::WindowExt as _;
use gpui_kit::{px, size};

use super::proxy::Proxy;
use super::session::choose_in_menu;
use super::sessions::{click, click_in_dialog, has_dialog};
use super::*;

const START: &str = "POST /api/agents {";

fn has_pane(store: &Entity<Store>, cx: &mut VisualTestContext, id: &str) -> bool {
    store.read_with(cx, |store, cx| store.review.read(cx).of(id).pane_open)
}

/// Waits for a conversation in the folder other than `before`, and says whether its pane is open. It is ready to
/// be typed in.
#[track_caller]
fn comes_with_pane(store: &Entity<Store>, cx: &mut VisualTestContext, before: &str, cwd: &str) -> bool {
    run_until(store, cx, |store| {
        !store.is_open(before) && store.session().is_some_and(|s| s.is_ready() && s.agent.cwd == cwd)
    });
    wait(cx, |cx| !has_dialog(cx));
    wait(cx, |cx| cx.update(|window, cx| window.has_focused_input(cx)));
    type_text(cx, "x");
    assert_eq!(draft_text(store, cx), "x");
    let id = store.read_with(cx, |store, _| open_id(store).unwrap().to_owned());
    assert_eq!(shows(cx, "Close pane"), has_pane(store, cx, &id));
    has_pane(store, cx, &id)
}

#[gpui::test]
fn a_new_conversation_opens_its_review(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let [main, fix, docs, container] =
        ["Plan the release", "Fix the parser", "Write the docs", "Set up the repository"]
            .map(|title| harness.titled(title));
    let (store, cx) = open_listed(harness.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(1300.)));
    let reset = |cx: &mut VisualTestContext| {
        select(&store, cx, fix.id());
        assert!(!has_pane(&store, cx, fix.id()));
    };

    // A checkout without conversations starts one.
    block_on(harness.api.delete_session(&main.session_file)).unwrap();
    run_until(&store, cx, |store| store.overview().folder(&main.cwd).is_some_and(|f| f.rows.is_empty()));
    reset(cx);
    click(cx, "p-1/main");
    assert!(comes_with_pane(&store, cx, fix.id(), &main.cwd), "an empty checkout");
    reset(cx);
    click(cx, "New conversation in p-1/docs");
    assert!(comes_with_pane(&store, cx, fix.id(), &docs.cwd), "the label's button");
    reset(cx);
    // The picker lists the folders of session files once, and the server finds the new one after a moment.
    let is_listed = || block_on(harness.api.list_projects()).unwrap().iter().any(|p| p.cwd == main.cwd);
    wait(cx, |_| is_listed());
    press(cx, "cmd-k c");
    click_in_dialog(cx, "p-1/main");
    assert!(comes_with_pane(&store, cx, fix.id(), &main.cwd), "the picker");
    reset(cx);
    choose_in_menu(cx, "New conversation in this folder");
    assert!(comes_with_pane(&store, cx, fix.id(), &fix.cwd), "the menu");
    reset(cx);
    click(cx, "New worktree in p-1");
    wait(cx, |cx| shows(cx, "Create worktree"));
    type_text(cx, "new");
    press(cx, "enter");
    assert!(comes_with_pane(&store, cx, fix.id(), &format!("{}/new", container.cwd)), "a worktree");
}

#[gpui::test]
fn one_that_goes_on_does_not(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let [main, fix, docs] =
        ["Plan the release", "Fix the parser", "Write the docs"].map(|title| harness.titled(title));
    let (store, cx) = open_listed(harness.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(1300.)));
    select(&store, cx, fix.id());
    click(cx, "Write the docs, docs, Closed");
    assert!(!comes_with_pane(&store, cx, fix.id(), &docs.cwd), "resumed");
    let id = store.read_with(cx, |store, _| open_id(store).unwrap().to_owned());
    press(cx, "backspace");
    block_on(harness.api.close_agent(&id)).unwrap();
    click(cx, "Reopen");
    assert!(!comes_with_pane(&store, cx, &id, &docs.cwd), "reopened");
    drop(harness.api.prompt(main.id(), "crash", &[], None));
    run_until(&store, cx, |store| store.agents[main.id()].status == "exited");
    click(cx, "Plan the release, main, Closed");
    assert!(!comes_with_pane(&store, cx, &id, &main.cwd), "restarted");
}

#[gpui::test]
fn a_narrow_window_shows_the_conversation(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let chat = &harness.conversations[0];
    let (store, cx) = open_listed(harness.api.clone(), cx);
    cx.simulate_resize(size(px(1000.), px(800.)));
    select(&store, cx, chat.id());
    choose_in_menu(cx, "New conversation in this folder");
    assert!(!comes_with_pane(&store, cx, chat.id(), &chat.cwd));
}

#[gpui::test]
fn one_that_the_user_left_before_it_came_has_no_pane(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let proxy = Proxy::new(&harness);
    let [main, fix] = ["Plan the release", "Fix the parser"].map(|title| harness.titled(title));
    let container = &harness.titled("Set up the repository").cwd;
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(1300.)));
    select(&store, cx, fix.id());
    let new = |store: &Store| {
        let known = [main.id(), fix.id()];
        store.agents.keys().filter(|id| !known.contains(&id.as_str())).cloned().collect::<Vec<_>>()
    };
    proxy.hold_answers(Some(START));
    store.update(cx, |store, cx| store.start_in(&main.cwd, cx));
    run_until(&store, cx, |store| new(store).len() == 1);
    select(&store, cx, main.id());
    proxy.hold_answers(Some("POST /api/worktrees"));
    run_until(&store, cx, Store::is_idle);
    let mut made = store.update(cx, |store, cx| store.create_worktree(container, "new", None, cx));
    run_until(&store, cx, |store| new(store).len() == 2);
    select(&store, cx, fix.id());
    proxy.hold_answers(None);
    wait(cx, |_| block_on(futures_lite::future::poll_once(&mut made)).is_some());
    assert!(store.read_with(cx, |store, _| store.is_open(fix.id())));
    let ids = store.read_with(cx, |store, _| store.agents.keys().cloned().collect::<Vec<_>>());
    assert_eq!(ids.len(), 4);
    assert!(ids.iter().all(|id| !has_pane(&store, cx, id)));
}
