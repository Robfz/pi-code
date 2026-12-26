//! The model picker, the context meter, and the session menu with its dialogs.

use std::sync::Arc;

use futures_lite::future::block_on;
use gpui_kit::Window;
use gpui_kit::component::notification::NotificationDelivery;
use gpui_kit::component::{Theme, WindowExt as _};
use pi_code_client::protocol::{AgentInfo, Entry, EntryBody, Message};

use super::proxy::Proxy;
use super::recording::Recording;
use super::*;

/// Clicks the element named `label` once it is there.
#[track_caller]
fn click(cx: &mut VisualTestContext, label: &str) {
    wait(cx, |cx| shows(cx, label));
    let position = cx.update(|window, _| window.find_by_label(label).bounds().center());
    cx.simulate_click(position, Default::default());
}

fn click_id(cx: &mut VisualTestContext, id: &'static str) {
    cx.update(|window, cx| window.click(id, cx));
}

#[track_caller]
pub fn choose_in_menu(cx: &mut VisualTestContext, label: &str) {
    click_id(cx, "session-menu");
    let item = |window: &mut Window| {
        window.try_find("popup-menu")?;
        window.within("popup-menu").try_find_by_label(label)
    };
    wait(cx, |cx| cx.update(|window, _| item(window).is_some_and(|item| item.visible())));
    let position = cx.update(|window, _| item(window).unwrap().bounds().center());
    cx.simulate_click(position, Default::default());
    wait(cx, |cx| cx.update(|window, _| window.try_find("popup-menu").is_none()));
}

fn dialog_is_open(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, _| window.try_find("surface").is_some())
}

fn picker_is_open(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, _| window.try_find("command").is_some())
}

/// The window's elements don't expose a notification's text; the system ones are recorded.
pub fn record_notifications(cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        cx.set_app_identity("pi-code.test", "Test");
        Theme::global_mut(cx).notification.delivery = NotificationDelivery::InAppAndSystem;
    });
}

pub fn was_notified(cx: &mut VisualTestContext, message: &str) -> bool {
    cx.shown_system_notifications().iter().any(|note| note.title == message)
}

fn label_of(cx: &mut VisualTestContext, id: &'static str) -> String {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.find(id).label().unwrap_or_default().to_owned()
    })
}

fn model_and_level(store: &Store) -> (&str, &str) {
    let state = store.session().unwrap().state.as_ref().unwrap();
    (&state.model.as_ref().unwrap().id, state.thinking_level.as_deref().unwrap())
}

#[gpui::test]
fn model_thinking_level_and_name(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/commands.jsonl"]);
    let id = harness.conversations[0].id();
    let (store, cx) = open_window(&harness, cx);
    record_notifications(cx);
    select(&store, cx, id);
    assert_eq!(label_of(cx, "model-picker"), "Claude Haiku 4.5 · Low");

    // Found by id, chosen with the keyboard.
    click_id(cx, "model-picker");
    wait(cx, |cx| shows(cx, "Claude Sonnet 4.5"));
    cx.simulate_input("anthropic/claude-son");
    wait(cx, |cx| !shows(cx, "Claude Haiku 4.5"));
    cx.simulate_keystrokes("enter");
    run_until(&store, cx, |store| model_and_level(store) == ("claude-sonnet-4-5", "low"));
    wait(cx, |cx| !picker_is_open(cx));

    click_id(cx, "model-picker");
    click(cx, "high");
    run_until(&store, cx, |store| model_and_level(store).1 == "high");
    cx.simulate_keystrokes("escape");
    wait(cx, |cx| !picker_is_open(cx));
    assert_eq!(label_of(cx, "model-picker"), "Claude Sonnet 4.5 · High");

    choose_in_menu(cx, "Rename");
    wait(cx, dialog_is_open);
    cx.simulate_input("  Renamed ");
    cx.simulate_keystrokes("enter");
    run_until(&store, cx, |store| store.session().unwrap().agent.session_name.as_deref() == Some("Renamed"));
    wait(cx, |cx| !dialog_is_open(cx));

    // The recording has no more of these commands, so pi refuses them.
    let refusal = "fake-pi: unexpected command (expected clear_queue)";
    assert!(!was_notified(cx, refusal));
    click_id(cx, "model-picker");
    click(cx, "Claude Haiku 4.5");
    wait(cx, |cx| was_notified(cx, refusal));
    assert_eq!(label_of(cx, "model-picker"), "Claude Sonnet 4.5 · High");
}

#[gpui::test]
fn compacting(cx: &mut TestAppContext) {
    let harness = Harness::start(&["compaction"]);
    let proxy = Proxy::new(&harness);
    let id = harness.conversations[0].id();
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    record_notifications(cx);
    let answers = |store: &Store| {
        let entries = &store.session().unwrap().transcript.entries;
        let answer =
            |e: &&Arc<Entry>| matches!(e.body, EntryBody::Message { message: Message::Assistant(_) });
        (entries.iter().filter(answer).count(), store.session().unwrap().live.run.active)
    };
    select(&store, cx, id);
    send_prompt(&store, cx, id);
    run_until(&store, cx, |store| answers(store) == (1, false));

    // pi reports its own failures as the run's error, and the dialog stays.
    choose_in_menu(cx, "Compact");
    click(cx, "Compact");
    run_until(&store, cx, |store| {
        store.session().unwrap().live.run.last_error.as_deref()
            == Some("Compaction failed: Nothing to compact (session too small)")
    });
    wait(cx, |cx| shows(cx, "Compact"));
    assert!(dialog_is_open(cx));
    assert!(cx.update(|window, cx| window.notifications(cx).is_empty()));
    cx.simulate_keystrokes("escape");
    wait(cx, |cx| !dialog_is_open(cx));

    for _ in 0..3 {
        block_on(harness.api.bash(id, "seq 1 2100", false)).unwrap();
    }
    send_prompt(&store, cx, id);
    run_until(&store, cx, |store| answers(store) == (2, false));
    choose_in_menu(cx, "Compact");
    click(cx, "Instructions (optional)");
    cx.simulate_input("Keep the codeword.");
    proxy.hold(Some("\"compact\""));
    click(cx, "Compact");
    wait(cx, |cx| cx.update(|window, _| window.find("compact").disabled() == Some(true)));
    assert!(comes_to_rest(cx));
    proxy.hold(None);
    wait(cx, |cx| was_notified(cx, "Context compacted"));
    wait(cx, |cx| !dialog_is_open(cx));
    run_until(&store, cx, |store| {
        let entries = &store.session().unwrap().transcript.entries;
        entries.iter().any(|entry| matches!(entry.body, EntryBody::Compaction { .. }))
    });
}

#[gpui::test]
fn forking_and_cloning(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/session.jsonl"]);
    let id = harness.conversations[0].id();
    let (store, cx) = open_window(&harness, cx);
    record_notifications(cx);
    select(&store, cx, id);
    assert_eq!(label_of(cx, "context-meter"), "Session stats: 42% context, $1.28 (sa $0.031)");

    let shown = |store: &Store| {
        let conversation = store.conversation.as_ref().unwrap();
        let file = conversation.session.as_ref().unwrap().agent.session_file.clone().unwrap();
        (
            file.rsplit_once('/').unwrap().1.to_owned(),
            conversation.turns().iter().map(|turn| turn.steps.len()).sum(),
        )
    };
    assert_eq!(store.read_with(cx, |store, _| shown(store)), ("session.jsonl".into(), 3));

    let work = store.update(cx, |store, cx| {
        let is_work = |row: &&Row| matches!(row.kind, RowKind::Worked { .. });
        let key = rows(store.conversation.as_ref().unwrap()).find(is_work).unwrap().key.clone();
        store.set_open(&key, key.clone(), true, cx);
        key
    });
    let is_open = |store: &Store| store.conversation.as_ref().unwrap().is_open(&work, false);
    assert!(store.read_with(cx, |store, _| is_open(store)));

    let message = "Fix it, and have a reviewer look at the change.";
    choose_in_menu(cx, "Fork");
    click(cx, message);
    run_until(&store, cx, |store| shown(store) == ("forked.jsonl".into(), 1));
    assert!(!store.read_with(cx, |store, _| is_open(store)), "another branch");
    wait(cx, |cx| was_notified(cx, "Forked into a new session") && !dialog_is_open(cx));
    // The message is in the composer, ready to be changed.
    cx.simulate_input("!");
    store.read_with(cx, |store, cx| {
        assert_eq!(store.drafts.read(cx).get(id).unwrap().text, format!("{message}!"));
    });
    wait(cx, |cx| label_of(cx, "context-meter") == "Session stats: 11% context, $0.042");

    choose_in_menu(cx, "Clone");
    run_until(&store, cx, |store| shown(store) == ("cloned.jsonl".into(), 1));
    wait(cx, |cx| was_notified(cx, "Cloned the session"));
}

#[gpui::test]
fn what_can_be_forked_from_shows_what_is_in_it(cx: &mut TestAppContext) {
    let long = format!("Safe\u{202e}gnp.exe\nand {}", "more ".repeat(20_000));
    let recording = Recording::with("dev/session.jsonl", "Why does the build fail?", &long);
    let harness = Harness::start(&[recording.path()]);
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, harness.conversations[0].id());
    choose_in_menu(cx, "Fork");
    wait(cx, |cx| shows(cx, "Fix it, and have a reviewer look at the change."));
    let label = cx.update(|window, _| window.within("surface").find("u1").label().unwrap().to_owned());
    assert!(label.starts_with("Safe\\u{202e}gnp.exe\nand more more") && label.ends_with('…'), "{label:.100}");
    assert!(label.chars().count() < 500);
}

#[gpui::test]
fn starting_stopping_and_closing(cx: &mut TestAppContext) {
    let harness = Harness::start(&["abort"]);
    let (id, cwd) = (harness.conversations[0].id(), &harness.conversations[0].cwd);
    let (store, cx) = open_window(&harness, cx);
    let open_agent = |store: &Store| store.conversation.as_ref().map(|c| c.agent_id.clone());
    select(&store, cx, id);

    choose_in_menu(cx, "New conversation in this folder");
    run_until(&store, cx, |store| open_agent(store).is_some_and(|open| open != id));
    run_until(&store, cx, |store| store.session().is_some_and(|s| s.is_ready() && s.agent.cwd == *cwd));
    let started = store.read_with(cx, |store, _| open_agent(store)).unwrap();
    // A dialog is about its conversation: it goes when another one is shown.
    choose_in_menu(cx, "Rename");
    wait(cx, dialog_is_open);
    select(&store, cx, id);
    wait(cx, |cx| !dialog_is_open(cx));

    select(&store, cx, &started);
    choose_in_menu(cx, "Close conversation");
    run_until(&store, cx, |store| open_agent(store).is_none());
    run_until(&store, cx, |store| !store.agents.contains_key(&started));

    select(&store, cx, id);
    let running = |store: &Store| store.session().is_some_and(|s| s.live.run.active);
    send_prompt(&store, cx, id);
    run_until(&store, cx, running);
    choose_in_menu(cx, "Stop run");
    run_until(&store, cx, |store| !running(store));

    // Closing asks first when it stops a run.
    send_prompt(&store, cx, id);
    run_until(&store, cx, running);
    choose_in_menu(cx, "Close conversation");
    wait(cx, dialog_is_open);
    assert_eq!(store.read_with(cx, |store, _| open_agent(store)).as_deref(), Some(id));
    click(cx, "Close");
    run_until(&store, cx, |store| open_agent(store).is_none());
}

#[gpui::test]
fn restarting(cx: &mut TestAppContext) {
    let harness = Harness::start(&["history"]);
    // pi exits: the harness has no fixture for this folder.
    let cwd = format!("{}-exits", harness.conversations[0].cwd);
    std::fs::create_dir(&cwd).unwrap();
    let id = block_on(harness.api.open_agent(&cwd)).unwrap().id;
    let exited = harness.wait_for(&id, |s| s.agent.status == "exited").agent;
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, &id);

    choose_in_menu(cx, "Restart");
    run_until(&store, cx, |store| {
        let restarted = |agent: &AgentInfo| agent.started_at != exited.started_at && agent.status == "exited";
        store.agents.get(&id).is_some_and(restarted)
    });
}
