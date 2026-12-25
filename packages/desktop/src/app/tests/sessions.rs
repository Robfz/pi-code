//! Starting, resuming, searching and closing conversations from the sidebar, and notifications.

use std::fs;
use std::thread;
use std::time::{Duration, Instant};

use futures_lite::future::block_on;
use gpui_kit::component::WindowExt as _;
use gpui_kit::test::{TestEventExt as _, TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{MouseButton, Role, SystemNotificationResponse, TestAppContext, VisualTestContext};

use super::harness::Harness;
use super::{TIMEOUT, attention, open_window, run_until, select, send_prompt};

/// Runs the app until `ready`, asked after each frame.
fn wait(cx: &mut VisualTestContext, mut ready: impl FnMut(&mut VisualTestContext) -> bool) {
    let start = Instant::now();
    loop {
        cx.run_until_parked();
        cx.update(|window, cx| window.render_frame(cx));
        if ready(cx) {
            return;
        }
        assert!(start.elapsed() < TIMEOUT, "timed out; rows: {:?}", rows(cx));
        thread::sleep(Duration::from_millis(5));
        cx.executor().advance_clock(Duration::from_millis(50));
    }
}

/// The accessible names of the sidebar's rows: title, place and status.
fn rows(cx: &mut VisualTestContext) -> Vec<String> {
    let rows = cx.update(|window, _| window.find_all_by_role(Role::ListItem));
    rows.iter().filter_map(|row| Some(row.label()?.to_string())).collect()
}

fn wait_for_rows(cx: &mut VisualTestContext, expected: &[&str]) {
    wait(cx, |cx| rows(cx) == expected);
}

fn is_shown(cx: &mut VisualTestContext, label: &str) -> bool {
    cx.update(|window, _| !window.find_all_by_label(label).is_empty())
}

/// Clicks the last element named `label` once there is one: a dialog's come after the sidebar's.
fn click(cx: &mut VisualTestContext, label: &str) {
    wait(cx, |cx| is_shown(cx, label));
    cx.update(|window, cx| {
        let position = window.find_all_by_label(label).last().unwrap().bounds().center();
        window.pointer_move(position, None, cx);
        window.pointer_down(position, MouseButton::Left, cx);
        window.pointer_up(position, MouseButton::Left, cx);
    });
}

fn press(cx: &mut VisualTestContext, key: &str) {
    cx.update(|window, cx| window.press(key, cx));
}

fn input(cx: &mut VisualTestContext, text: &str) {
    cx.update(|window, cx| window.input(text, cx));
}

fn has_dialog(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| window.has_active_dialog(cx))
}

#[gpui::test]
fn a_known_project_starts_a_conversation(cx: &mut TestAppContext) {
    let harness = Harness::start(&["past-session"]);
    let (store, cx) = open_window(&harness, cx);
    click(cx, "New conversation");
    wait(cx, |cx| is_shown(cx, "p-1"));
    press(cx, "enter");
    run_until(&store, cx, |store| store.session().is_some_and(|s| s.agent.status == "ready"));
    store.read_with(cx, |store, _| {
        assert_eq!(store.session().unwrap().agent.cwd, harness.conversations[0].cwd);
        assert_eq!(store.agents.len(), 1);
    });
    assert!(!has_dialog(cx));
}

#[gpui::test]
fn a_typed_path_is_completed(cx: &mut TestAppContext) {
    let harness = Harness::start(&["past-session"]);
    let cwd = &harness.conversations[0].cwd;
    let projects = cwd.rsplit_once('/').unwrap().0;
    let (store, cx) = open_window(&harness, cx);
    click(cx, "New conversation");
    wait(cx, has_dialog);

    input(cx, "~/nothing-here");
    wait(cx, |cx| is_shown(cx, "Start in ~/nothing-here"));
    press(cx, "enter");
    wait(cx, |cx| is_shown(cx, "Can't resolve ~/nothing-here: pick a folder from the list."));
    press(cx, "cmd-a");
    input(cx, "/outside");
    press(cx, "enter");
    let refusal = block_on(harness.api.open_agent("/outside")).unwrap_err().to_string();
    wait(cx, |cx| is_shown(cx, &refusal));
    assert!(has_dialog(cx));

    // The first folder follows the row that starts in the path as typed.
    press(cx, "cmd-a");
    input(cx, "~/proj");
    wait(cx, |cx| is_shown(cx, "projects"));
    press(cx, "down");
    press(cx, "enter");
    wait(cx, |cx| is_shown(cx, &format!("Start in {projects}")));
    input(cx, "p-1");
    wait(cx, |cx| is_shown(cx, &format!("Start in {cwd}")));
    press(cx, "enter");
    run_until(&store, cx, |store| store.session().is_some_and(|s| s.agent.cwd == *cwd));
    assert!(!has_dialog(cx));
}

#[gpui::test]
fn a_folders_arrow_starts_in_it(cx: &mut TestAppContext) {
    let harness = Harness::start(&["past-session"]);
    let (store, cx) = open_window(&harness, cx);
    click(cx, "New conversation");
    wait(cx, has_dialog);
    input(cx, "~/projects/");
    click(cx, "Start in p-1");
    run_until(&store, cx, |store| store.session().is_some());
    store.read_with(cx, |store, _| {
        assert_eq!(store.session().unwrap().agent.cwd, harness.conversations[0].cwd);
        assert_eq!(store.agents.len(), 1);
    });
}

#[gpui::test]
fn a_past_session_is_resumed_once(cx: &mut TestAppContext) {
    let harness = Harness::start(&["past-session", "history"]);
    let (past, other) = (&harness.conversations[0], harness.conversations[1].id());
    let (store, cx) = open_window(&harness, cx);
    let is_past_open = |store: &crate::store::Store| {
        store.session().is_some_and(|s| s.agent.session_file.as_ref() == Some(&past.session_file))
    };
    wait_for_rows(cx, &["New conversation, main · p-2, Idle", "Walk me through p-1, p-1, Closed"]);
    click(cx, "Walk me through p-1, p-1, Closed");
    run_until(&store, cx, is_past_open);
    wait_for_rows(cx, &["Walk me through p-1, main · p-1, Idle", "New conversation, main · p-2, Idle"]);
    let resumed = store.read_with(cx, |store, _| store.session().unwrap().agent.id.clone());

    // It is an agent now: opening it again selects that one.
    select(&store, cx, other);
    click(cx, "Walk me through p-1, main · p-1, Idle");
    run_until(&store, cx, is_past_open);
    store.read_with(cx, |store, _| {
        assert_eq!(store.session().unwrap().agent.id, resumed);
        assert_eq!(store.agents.len(), 2);
    });
}

#[gpui::test]
fn an_exited_agent_is_restarted(cx: &mut TestAppContext) {
    let harness = Harness::start(&["history"]);
    let projects = harness.conversations[0].cwd.rsplit_once('/').unwrap().0;
    // pi exits: the harness has no fixture for this folder.
    let cwd = format!("{projects}/broken");
    fs::create_dir(&cwd).unwrap();
    let agent = block_on(harness.api.open_agent(&cwd)).unwrap();
    harness.wait_for(&agent.id, |s| s.agent.status == "exited");
    let (store, cx) = open_window(&harness, cx);
    wait_for_rows(cx, &["New conversation, main · p-1, Idle", "New conversation, broken, Closed"]);
    click(cx, "New conversation, broken, Closed");
    run_until(&store, cx, |store| store.session().is_some_and(|s| s.agent.id == agent.id));
    harness.wait_for(&agent.id, |s| s.agent.started_at != agent.started_at);
}

#[gpui::test]
fn search_finds_folders_and_titles(cx: &mut TestAppContext) {
    let harness = Harness::start(&["past-session", "past-session", "history"]);
    let (_, cx) = open_window(&harness, cx);
    let all = [
        "New conversation, main · p-3, Idle",
        "Walk me through p-2, p-2, Closed",
        "Walk me through p-1, p-1, Closed",
    ];
    wait_for_rows(cx, &all);

    click(cx, "Search");
    input(cx, "PROJECTS/p-1");
    wait_for_rows(cx, &all[2..]);
    press(cx, "cmd-a");
    input(cx, "walk me");
    wait_for_rows(cx, &all[1..]);
    press(cx, "cmd-a");
    input(cx, "nothing like it");
    wait_for_rows(cx, &[]);
    press(cx, "escape");
    wait_for_rows(cx, &all);
}

#[gpui::test]
fn closing_asks_only_during_a_run(cx: &mut TestAppContext) {
    let harness = Harness::start(&["history", "long-stream@1"]);
    let [idle, running] = [0, 1].map(|i| harness.conversations[i].id());
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, running);
    send_prompt(&store, cx, running);
    run_until(&store, cx, |store| store.agents.get(running).is_some_and(|a| a.is_streaming));

    click(cx, "Close New conversation");
    run_until(&store, cx, |store| !store.agents.contains_key(idle));
    assert!(!has_dialog(cx));

    wait(cx, |cx| rows(cx).len() == 1);
    let close = {
        let title = store.read_with(cx, |store, _| store.title(&store.agents[running]));
        format!("Close {title}")
    };
    click(cx, &close);
    wait(cx, has_dialog);
    click(cx, "Cancel");
    wait(cx, |cx| !has_dialog(cx));
    assert!(store.read_with(cx, |store, _| store.agents.contains_key(running)));

    click(cx, &close);
    wait(cx, has_dialog);
    click(cx, "Close");
    run_until(&store, cx, |store| store.agents.is_empty() && store.conversation.is_none());
}

#[gpui::test]
fn attention_out_of_sight_notifies(cx: &mut TestAppContext) {
    let harness = Harness::start(&["short-answer", "short-answer", "short-answer"]);
    let [old, on_screen, away] = [0, 1, 2].map(|i| harness.conversations[i].id());
    drop(harness.api.prompt(old, "Go", &[], None));
    harness.wait_for(old, |s| s.agent.attention == "finished");
    cx.update(|cx| cx.set_app_identity("test", "Test"));

    let (store, cx) = open_window(&harness, cx);
    cx.update(|window, _| window.activate_window());
    select(&store, cx, on_screen);
    send_prompt(&store, cx, on_screen);
    run_until(&store, cx, |store| !store.session().unwrap().transcript.entries.is_empty());
    run_until(&store, cx, |store| {
        !store.agents[on_screen].is_streaming && attention(store, on_screen) == "none"
    });
    send_prompt(&store, cx, away);
    wait(cx, |cx| !cx.shown_system_notifications().is_empty());
    let shown = cx.shown_system_notifications();
    assert_eq!(shown.len(), 1);
    assert_eq!((shown[0].tag.as_ref(), shown[0].title.as_ref()), (away, "p-3"));
    let answer = harness.snapshot(away).transcript.entries;
    assert!(!shown[0].body.is_empty() && shown[0].body != "Run finished", "{answer:?}");

    // Clicking it opens the conversation, which outdates it.
    let response = SystemNotificationResponse { tag: away.to_owned().into(), action_id: None };
    cx.simulate_system_notification_response(response);
    run_until(&store, cx, |store| store.session().is_some_and(|s| s.agent.id == away));
    wait(cx, |cx| cx.delivered_system_notifications().is_empty());
}
