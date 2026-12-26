//! Starting, resuming and closing conversations, and notifications.

use std::fs;

use futures_lite::future::block_on;
use gpui_kit::component::WindowExt as _;
use gpui_kit::test::{ElementSnapshot, TestEventExt as _, TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    ElementId, MouseButton, Pixels, Point, Role, SystemNotificationResponse, TestAppContext,
    VisualTestContext,
};

use super::harness::Harness;
use super::proxy::Proxy;
use super::recording::Recording;
use super::{
    attention, open_listed, open_window, open_window_on, press, run_until, select, send_prompt, shows,
    type_text, wait,
};

/// The accessible names of the sidebar's conversations: title, place and status.
pub fn rows(cx: &mut VisualTestContext) -> Vec<String> {
    let rows = cx.update(|window, _| window.find_all_by_role(Role::ListItem));
    rows.iter().filter_map(|row| Some(row.label()?.to_string())).collect()
}

#[track_caller]
pub fn wait_for_rows(cx: &mut VisualTestContext, expected: &[&str]) {
    wait(cx, |cx| rows(cx) == expected);
}

/// Clicks the last element named `label` once there is one: a dialog's come after the sidebar's.
pub fn click(cx: &mut VisualTestContext, label: &str) {
    wait(cx, |cx| shows(cx, label));
    let position = cx.update(|window, _| window.find_all_by_label(label).last().unwrap().bounds().center());
    click_at(cx, position);
}

/// Clicks the last element named `label` in a dialog, once there is one.
#[track_caller]
pub fn click_in_dialog(cx: &mut VisualTestContext, label: &str) {
    wait(cx, |cx| !in_dialogs(cx, label).is_empty());
    let position = in_dialogs(cx, label).last().unwrap().bounds().center();
    click_at(cx, position);
}

/// The elements named `label` in dialogs, those of the one on top last.
pub fn in_dialogs(cx: &mut VisualTestContext, label: &str) -> Vec<ElementSnapshot> {
    let named = cx.update(|window, _| window.find_all_by_label(label));
    let is_in_dialog =
        |element: &ElementSnapshot| element.path().iter().any(|id| *id == ElementId::from("surface"));
    named.into_iter().filter(is_in_dialog).collect()
}

fn click_at(cx: &mut VisualTestContext, position: Point<Pixels>) {
    cx.update(|window, cx| {
        window.pointer_move(position, None, cx);
        window.pointer_down(position, MouseButton::Left, cx);
        window.pointer_up(position, MouseButton::Left, cx);
    });
}

pub fn has_dialog(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| window.has_active_dialog(cx))
}

#[gpui::test]
fn a_known_project_starts_a_conversation(cx: &mut TestAppContext) {
    let harness = Harness::start(&["past-session"]);
    let (store, cx) = open_window(&harness, cx);
    click(cx, "New conversation");
    // In the dialog, over the one in the sidebar.
    wait(cx, |cx| cx.update(|window, _| window.find_all_by_label("p-1").len() == 2));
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

    type_text(cx, "~/nothing-here");
    wait(cx, |cx| shows(cx, "Start in ~/nothing-here"));
    press(cx, "enter");
    wait(cx, |cx| shows(cx, "Can't resolve ~/nothing-here: pick a folder from the list."));
    press(cx, "cmd-a");
    type_text(cx, "/outside");
    press(cx, "enter");
    let refusal = block_on(harness.api.open_agent("/outside")).unwrap_err().to_string();
    wait(cx, |cx| shows(cx, &refusal));
    assert!(has_dialog(cx));

    // The first folder follows the row that starts in the path as typed.
    press(cx, "cmd-a");
    type_text(cx, "~/proj");
    wait(cx, |cx| shows(cx, "projects"));
    press(cx, "down");
    press(cx, "enter");
    wait(cx, |cx| shows(cx, &format!("Start in {projects}")));
    type_text(cx, "p-1");
    wait(cx, |cx| shows(cx, &format!("Start in {cwd}")));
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
    type_text(cx, "~/projects/");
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
    wait_for_rows(
        cx,
        &[
            "New conversation, main · p-2, Idle",
            "Walk me through p-1, Closed",
            "New conversation, main, Idle",
        ],
    );
    click(cx, "Walk me through p-1, Closed");
    run_until(&store, cx, is_past_open);
    wait_for_rows(
        cx,
        &[
            "Walk me through p-1, main · p-1, Idle",
            "New conversation, main · p-2, Idle",
            "Walk me through p-1, main, Idle",
            "New conversation, main, Idle",
        ],
    );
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
    click(cx, "New conversation, Closed");
    run_until(&store, cx, |store| store.session().is_some_and(|s| s.agent.id == agent.id));
    harness.wait_for(&agent.id, |s| s.agent.started_at != agent.started_at);
}

#[gpui::test]
fn closing_asks_when_a_draft_is_lost(cx: &mut TestAppContext) {
    let harness = Harness::start(&["history"]);
    let id = harness.conversations[0].id();
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, id);
    type_text(cx, "unsent");
    let close = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| window.click("session-menu", cx));
        click(cx, "Close conversation");
        wait(cx, has_dialog);
    };
    close(cx);
    click(cx, "Cancel");
    wait(cx, |cx| !has_dialog(cx));
    assert!(store.read_with(cx, |store, _| store.agents.contains_key(id)));
    close(cx);
    click(cx, "Close");
    run_until(&store, cx, |store| store.agents.is_empty() && store.conversation.is_none());
}

#[gpui::test]
fn attention_out_of_sight_notifies(cx: &mut TestAppContext) {
    let answer = Recording::run("All **done**.");
    let harness = Harness::start(&["short-answer", "short-answer", answer.path()]);
    let proxy = Proxy::new(&harness);
    let [old, on_screen, away] = [0, 1, 2].map(|i| harness.conversations[i].id());
    drop(harness.api.prompt(old, "Go", &[], None));
    harness.wait_for(old, |s| s.agent.attention == "finished");
    cx.update(|cx| cx.set_app_identity("test", "Test"));

    let (store, cx) = open_window_on(proxy.api.clone(), cx);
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
    assert_eq!(shown[0].body.as_ref(), "All **done**.");
    assert_eq!(proxy.snapshots(), 1, "only the open conversation's");

    // Clicking it opens the conversation, which outdates it.
    let response = SystemNotificationResponse { tag: away.to_owned().into(), action_id: None };
    cx.simulate_system_notification_response(response);
    run_until(&store, cx, |store| store.session().is_some_and(|s| s.agent.id == away));
    wait(cx, |cx| cx.delivered_system_notifications().is_empty());
}
