//! The palette: what it lists and finds, and what it opens.

use futures_lite::future::block_on;
use gpui_kit::Role;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use pi_code_client::overview::Overview;
use pi_code_client::protocol::SidebarPatch;

use super::keyboard::sign;
use super::proxy::Proxy;
use super::sessions::has_dialog;
use super::*;
use crate::store::Failed;
use crate::views::Keyboard;

/// Opens the window once it has every session of the harness.
fn open_with_all<'a>(
    harness: &Harness,
    api: Api,
    cx: &'a mut TestAppContext,
) -> (Entity<Store>, &'a mut VisualTestContext) {
    let (store, cx) = open_listed(api, cx);
    let is_listed = |store: &Store| {
        harness.conversations.iter().all(|c| !c.has_file() || store.sessions.contains_key(&c.session_file))
    };
    run_until(&store, cx, is_listed);
    (store, cx)
}

/// The names of the items in sight, and whether each can be picked.
fn items(cx: &mut VisualTestContext) -> Vec<(String, bool)> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        let items = window.find_all_by_role(Role::ListBoxOption);
        items
            .iter()
            .filter_map(|item| Some((item.label()?.to_owned(), item.disabled() != Some(true))))
            .collect()
    })
}

fn names(cx: &mut VisualTestContext) -> Vec<String> {
    items(cx).into_iter().map(|(name, _)| name).collect()
}

/// The name of the highlighted item.
fn highlighted(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        let items = window.find_all_by_role(Role::ListBoxOption);
        items.iter().find(|item| item.selected() == Some(true))?.label().map(str::to_owned)
    })
}

fn open_palette(cx: &mut VisualTestContext) {
    press(cx, "cmd-p");
    assert!(has_dialog(cx) && shows(cx, "Search or jump"));
}

const COMMANDS: [&str; 8] = [
    "New conversation",
    "Previous conversation",
    "Next conversation",
    "Open file",
    "Toggle sidebar",
    "Toggle review",
    "Settings",
    "Keyboard shortcuts",
];

#[gpui::test]
fn its_keys_open_and_close_it(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let (store, cx) = open_with_all(&harness, harness.api.clone(), cx);
    select(&store, cx, harness.conversations[0].id());
    for (open, close) in [
        ("cmd-p", "cmd-p"),
        ("cmd-k p", "cmd-k cmd-p"),
        ("cmd-p", "escape"),
        ("cmd-p", "z escape"),
        ("cmd-p", "Q u e s escape"),
        ("cmd-p", "cmd-k escape"),
    ] {
        press(cx, open);
        assert!(has_dialog(cx), "{open}");
        // Whatever was typed the last time is gone.
        assert!(names(cx).len() > 1, "{open}");
        press(cx, close);
        assert!(!has_dialog(cx), "{close}");
        assert_eq!(sign(cx), None);
    }
    // The composer has the focus again, and got nothing of it.
    type_text(cx, "a");
    assert_eq!(draft_text(&store, cx), "a");

    // Its own keys are the only ones, and not while something is over it.
    open_palette(cx);
    press(cx, "cmd-b cmd-k b");
    assert_eq!(sign(cx).as_deref(), Some("⌘K B is off while a dialog is open"));
    assert!(store.read_with(cx, |store, _| store.sidebar_open));
    press(cx, "cmd-k h");
    wait(cx, |cx| shows(cx, "Keyboard shortcuts: ⌘K H"));
    press(cx, "cmd-p cmd-k p");
    assert_eq!(sign(cx).as_deref(), Some("⌘K P is off while a dialog is open"));
    press(cx, "cmd-k escape");
    assert!(shows(cx, "Keyboard shortcuts: ⌘K H"));
    press(cx, "escape");
    wait(cx, |cx| !shows(cx, "Keyboard shortcuts: ⌘K H"));
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    press(cx, "q u e s t i o n");
    assert_eq!(names(cx), ["Question 1, main · p-1, Idle"]);
    press(cx, "cmd-p");
    assert!(!has_dialog(cx));
}

#[gpui::test]
fn it_lists_the_latest_and_finds_the_rest(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout", "past-session:9"]);
    let (store, cx) = open_with_all(&harness, harness.api.clone(), cx);
    select(&store, cx, harness.titled("Plan the release").id());
    open_palette(cx);
    let listed = names(cx);
    let is_command = |name: &String| COMMANDS.contains(&name.as_str());
    assert_eq!(listed.iter().take_while(|name| !is_command(name)).count(), 8, "{listed:?}");

    type_text(cx, "fix PARSER");
    let found = names(cx);
    assert_eq!(found, ["Fix the parser, fix-parser · p-1/fix-parser, Idle", "p-1/fix-parser"]);
    press(cx, "cmd-a");
    type_text(cx, "p-1 docs");
    assert_eq!(names(cx), ["Write the docs, docs · p-1/docs, Closed", "p-1/docs"]);
    // Gone, with nothing that runs in it.
    press(cx, "cmd-a");
    type_text(cx, "gone");
    let gone = items(cx);
    assert_eq!(gone.len(), 2);
    assert!(gone.iter().all(|(_, can_be_picked)| !can_be_picked));
    assert_eq!((gone[1].0.as_str(), highlighted(cx)), ("p-1/gone, missing", None));
    press(cx, "enter down up enter");
    assert!(has_dialog(cx));

    press(cx, "cmd-a");
    type_text(cx, "conversation next");
    // There is no other one that runs in the folder.
    assert_eq!(items(cx), [("Next conversation".to_owned(), false)]);
    press(cx, "cmd-a");
    type_text(cx, "nothing like it");
    assert!(names(cx).is_empty());
    press(cx, "enter up down");
    press(cx, "cmd-a backspace");
    assert_eq!(names(cx), listed);
}

#[gpui::test]
fn picking_closes_it_and_opens_what_was_picked(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:3", "past-session:2", "layout"]);
    let (store, cx) = open_with_all(&harness, harness.api.clone(), cx);
    let [first, second, third] = [0, 1, 2].map(|ix| harness.conversations[ix].id());
    let past = &harness.conversations[3];
    select(&store, cx, first);
    // With the keys, with the pointer, by its folder.
    open_palette(cx);
    type_text(cx, "p-1 question");
    assert!(highlighted(cx).unwrap().starts_with("Question 1,"));
    press(cx, "down down up enter");
    assert!(!has_dialog(cx));
    run_until(&store, cx, |store| store.is_open(second) && store.session().is_some());
    type_text(cx, "a");
    assert_eq!(draft_text(&store, cx), "a");
    // Up from the first is the last.
    open_palette(cx);
    type_text(cx, "p-1 question");
    press(cx, "up enter");
    run_until(&store, cx, |store| store.is_open(third) && store.session().is_some());
    open_palette(cx);
    type_text(cx, "question 1");
    // The sidebar has one of that name too.
    let position = cx.update(|window, cx| {
        window.render_frame(cx);
        window.within("command").find_by_label("Question 1, main · p-1, Idle").bounds().center()
    });
    cx.simulate_click(position, Default::default());
    run_until(&store, cx, |store| store.is_open(first) && store.session().is_some());
    assert!(!has_dialog(cx));

    // A session is resumed, once.
    open_palette(cx);
    type_text(cx, "question 1 p-2");
    assert!(highlighted(cx).unwrap().ends_with(", Closed"), "{:?}", items(cx));
    press(cx, "enter");
    let is_past = |store: &Store| {
        store.session().is_some_and(|session| session.agent.session_file.as_ref() == Some(&past.session_file))
    };
    run_until(&store, cx, is_past);

    // A folder is its latest conversation.
    open_palette(cx);
    type_text(cx, "p-3/main");
    press(cx, "up enter");
    let release = harness.titled("Plan the release").id();
    run_until(&store, cx, |store| store.is_open(release) && store.session().is_some());

    // Commands do what their keys do, also those that open a dialog.
    open_palette(cx);
    type_text(cx, "toggle");
    press(cx, "enter");
    assert!(!has_dialog(cx) && !store.read_with(cx, |store, _| store.sidebar_open));
    open_palette(cx);
    type_text(cx, "shortcuts");
    press(cx, "enter");
    wait(cx, |cx| shows(cx, "Keyboard shortcuts: ⌘K H"));
    press(cx, "cmd-k h");
    assert!(!has_dialog(cx));
    open_palette(cx);
    type_text(cx, "new");
    press(cx, "enter");
    wait(cx, |cx| shows(cx, "Search projects, or type a path like ~/code/project"));
    press(cx, "escape");
    wait(cx, |cx| !has_dialog(cx));
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    type_text(cx, "b");
    assert_eq!(draft_text(&store, cx), "b");
}

#[gpui::test]
fn the_highlight_stays_on_its_conversation_and_goes_with_it(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:4"]);
    let (store, cx) = open_with_all(&harness, harness.api.clone(), cx);
    let ids: Vec<&str> = harness.conversations.iter().map(|c| c.id()).collect();
    select(&store, cx, ids[0]);
    let order = |overview: &Overview| {
        overview.running.iter().map(|listed| listed.row.key.to_string()).collect::<Vec<_>>()
    };
    let order = |store: &Store| order(&store.overview());
    open_palette(cx);
    press(cx, "down");
    assert!(highlighted(cx).unwrap().starts_with("Question 2,"));
    // Another one comes before it.
    block_on(harness.api.prompt(ids[3], "More", &[], None)).unwrap();
    run_until(&store, cx, |store| order(store) == [ids[3], ids[0], ids[1], ids[2]]);
    assert!(names(cx)[0].starts_with("Question 4,"));
    assert!(highlighted(cx).unwrap().starts_with("Question 2,"));
    // It is a session by now, which goes by its file.
    block_on(harness.api.close_agent(ids[1])).unwrap();
    run_until(&store, cx, |store| !store.agents.contains_key(ids[1]));
    assert_eq!(highlighted(cx).as_deref(), Some("Question 2, main · p-1, Closed"));

    // Nothing has the place of one that is gone, and Enter opens nothing.
    block_on(harness.api.delete_session(&harness.conversations[1].session_file)).unwrap();
    run_until(&store, cx, |store| store.sessions.len() == 3);
    assert_eq!(highlighted(cx), None);
    assert!(!names(cx).iter().any(|name| name.starts_with("Question 2,")));
    press(cx, "enter");
    assert!(has_dialog(cx) && store.read_with(cx, |store, _| store.is_open(ids[0])));
    press(cx, "down enter");
    run_until(&store, cx, |store| store.is_open(ids[3]));
}

#[gpui::test]
fn the_highlight_goes_from_a_conversation_that_is_being_deleted(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:3"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_with_all(&harness, proxy.api.clone(), cx);
    select(&store, cx, harness.conversations[0].id());
    open_palette(cx);
    press(cx, "down");
    assert!(highlighted(cx).unwrap().starts_with("Question 2,"));
    proxy.hold(Some("DELETE"));
    let target = crate::store::DeleteTarget::session(&harness.conversations[1].session_file);
    drop(store.update(cx, |store, cx| store.delete(&target, cx)));
    assert_eq!(highlighted(cx), None);
    press(cx, "enter");
    assert!(has_dialog(cx));
    proxy.hold(None);
}

/// Holds up the stream, so that the list goes on having what is there no more.
fn fall_behind(harness: &Harness, proxy: &Proxy, store: &Entity<Store>, cx: &mut VisualTestContext) {
    proxy.stall_after(Some("\"type\":\"sidebar\""));
    block_on(harness.api.patch_sidebar(&SidebarPatch::collapse(&harness.conversations[0].cwd, true)))
        .unwrap();
    run_until(store, cx, |_| proxy.is_stalled());
}

#[gpui::test]
fn one_that_ended_unseen_opens_as_itself_or_not_at_all(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:3"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_with_all(&harness, proxy.api.clone(), cx);
    let [first, second, third] = [0, 1, 2].map(|ix| &harness.conversations[ix]);
    select(&store, cx, first.id());
    let failures = count_events::<Failed>(&store, cx);
    fall_behind(&harness, &proxy, &store, cx);
    block_on(harness.api.close_agent(second.id())).unwrap();
    block_on(harness.api.delete_session(&second.session_file)).unwrap();
    drop(harness.api.prompt(third.id(), "crash", &[], None));
    harness.wait_for(third.id(), |s| s.agent.status == "exited");
    open_palette(cx);
    type_text(cx, "question 2");
    assert_eq!(names(cx).len(), 1);
    press(cx, "enter");
    run_until(&store, cx, |store| store.conversation.is_none());
    let closed = store.read_with(cx, |store, _| store.closed.clone()).unwrap();
    assert_eq!(closed.agent, second.id());

    // One whose pi exited is there still.
    open_palette(cx);
    type_text(cx, "question 3");
    press(cx, "enter");
    run_until(&store, cx, |store| store.is_open(third.id()) && store.session().is_some());
    assert_eq!(failures.get(), 0);
    proxy.stall_after(None);
    // Known to have exited, it is started again.
    run_until(&store, cx, |store| store.agents[third.id()].status == "exited");
    select(&store, cx, first.id());
    open_palette(cx);
    type_text(cx, "question 3");
    press(cx, "enter");
    run_until(&store, cx, |store| store.is_open(third.id()) && store.agents[third.id()].status == "ready");
    assert_eq!(proxy.requests("/restart").len(), 1);
}

#[gpui::test]
fn a_session_that_was_deleted_unseen_isnt_resumed(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat", "past-session:2"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_with_all(&harness, proxy.api.clone(), cx);
    select(&store, cx, harness.conversations[0].id());
    let failures = count_events::<Failed>(&store, cx);
    fall_behind(&harness, &proxy, &store, cx);
    let gone = &harness.conversations[1];
    block_on(harness.api.delete_session(&gone.session_file)).unwrap();
    open_palette(cx);
    type_text(cx, "question 1 p-2");
    press(cx, "enter");
    run_until(&store, cx, |store| failures.get() == 1 && store.opening().is_none());
    store.read_with(cx, |store, _| {
        assert!(store.is_open(harness.conversations[0].id()));
        assert_eq!(store.agents.len(), 1);
    });
}

#[gpui::test]
fn nothing_else_is_opened_while_one_is(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2", "past-session:1"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_with_all(&harness, proxy.api.clone(), cx);
    select(&store, cx, harness.conversations[0].id());
    proxy.hold(Some("POST /api/agents "));
    open_palette(cx);
    type_text(cx, "p-2 question");
    press(cx, "enter");
    run_until(&store, cx, |store| store.opening().is_some());
    open_palette(cx);
    let listed = items(cx);
    assert!(listed[..3].iter().any(|(name, _)| name == "Question 1, p-2, Working"), "{listed:?}");
    assert!(listed[..3].iter().all(|(_, can_be_picked)| !can_be_picked));
    // The commands don't open one.
    assert_eq!(highlighted(cx).as_deref(), Some("New conversation"));
    type_text(cx, "question");
    assert_eq!(highlighted(cx), None);
    press(cx, "enter");
    assert!(has_dialog(cx));
    // The first is highlighted once it can be picked.
    proxy.hold(None);
    run_until(&store, cx, |store| store.opening().is_none());
    assert!(items(cx).iter().take(3).all(|(_, can_be_picked)| *can_be_picked));
    assert_eq!(highlighted(cx).as_ref(), names(cx).first());
}

#[gpui::test]
fn names_cannot_pose_as_others(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/commands.jsonl"]);
    let id = harness.conversations[0].id();
    let (store, cx) = open_with_all(&harness, harness.api.clone(), cx);
    store.update(cx, |store, cx| {
        let mut agent = store.agents[id].clone();
        agent.session_name = Some("a\u{202e}b".into());
        store.agents.insert(id.to_owned(), agent);
        store.set_collapsed("/elsewhere", true, cx);
    });
    open_palette(cx);
    assert!(names(cx)[0].starts_with("a\\u{202e}b, "), "{:?}", names(cx));
}

#[gpui::test]
fn open_and_idle_it_draws_nothing(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let (_, cx) = open_with_all(&harness, harness.api.clone(), cx);
    open_palette(cx);
    // The caret blinks for a while.
    for _ in 0..80 {
        cx.executor().advance_clock(Duration::from_millis(100));
        cx.run_until_parked();
    }
    let before = Keyboard::renders();
    cx.executor().advance_clock(Duration::from_secs(20));
    cx.run_until_parked();
    assert_eq!(Keyboard::renders(), before);
    // A notice isn't a dialog over it.
    cx.update(|window, cx| window.push_notification(Notification::info("Something"), cx));
    press(cx, "cmd-p");
    assert!(!has_dialog(cx));
}
