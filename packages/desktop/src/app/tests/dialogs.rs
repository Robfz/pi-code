//! Dialogs, the agent's states and extension UI in the window.

use std::fs;

use gpui_kit::component::WindowExt as _;
use gpui_kit::{App, TestAppContext, VisualTestContext, Window};
use pi_code_client::api::DialogAnswer;
use serde_json::json;

use super::harness::Harness;
use super::proxy::Proxy;
use super::recording::Recording;
use super::*;
use crate::views::TYPING_PAUSE;

/// Draws the window until it is as `expected`.
#[track_caller]
pub fn draw_until(cx: &mut VisualTestContext, expected: impl Fn(&mut Window, &mut App) -> bool) {
    wait(cx, |cx| cx.update(&expected));
}

fn has(window: &Window, label: &str) -> bool {
    !window.find_all_by_label(label).is_empty()
}

/// Draws until the dialog titled `title` is there and takes answers.
pub fn dialog(cx: &mut VisualTestContext, title: &str) {
    dialog_comes_up(cx, title);
    cx.executor().advance_clock(TYPING_PAUSE);
    cx.run_until_parked();
}

/// Draws until the dialog titled `title` is there.
fn dialog_comes_up(cx: &mut VisualTestContext, title: &str) {
    draw_until(cx, |window, _| {
        let shown = window.try_find("dialog").is_some_and(|dialog| dialog.label() == Some(title));
        shown && window.within("dialog").find("close").disabled() != Some(true)
    });
}

fn click(cx: &mut VisualTestContext, id: &'static str) {
    cx.update(|window, cx| window.click(id, cx));
}

fn toasts(cx: &mut VisualTestContext) -> usize {
    cx.update(|window, cx| window.notifications(cx).len())
}

pub fn no_dialog(window: &mut Window, _: &mut App) -> bool {
    window.try_find("dialog").is_none()
}

#[gpui::test]
fn every_recorded_dialog_is_answered(cx: &mut TestAppContext) {
    let harness = Harness::start(&["extension-dialog"]);
    let proxy = Proxy::new(&harness);
    let conversation = &harness.conversations[0];
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    select(&store, cx, conversation.id());
    drop(harness.api.prompt(conversation.id(), conversation.prompt(), &[], None));

    dialog(cx, "S0 pick a fruit");
    assert_eq!(toasts(cx), 2);
    cx.update(|window, _| {
        assert!(has(window, "🔌 MCP: 2 servers enabled") && has(window, "s0 status text"));
        assert!(has(window, "s0 widget line 1\ns0 widget line 2") && has(window, "s0 below"));
        let bounds = |label: &str| window.find_by_label(label).bounds();
        let dialog = window.find("dialog").bounds();
        assert!(bounds("s0 widget line 1\ns0 widget line 2").bottom() <= dialog.top());
        assert!(bounds("s0 below").top() >= dialog.bottom());
    });
    assert_eq!(cx.window_title().as_deref(), Some("s0 title"));
    press(cx, "down enter");

    dialog(cx, "S0 confirm?");
    press(cx, "right enter");

    dialog(cx, "S0 input");
    cx.update(|window, cx| window.input("hello", cx));
    press(cx, "enter");

    dialog(cx, "S0 editor");
    press(cx, "escape");

    // Nobody answers this one: it expires after 1.5 s.
    dialog(cx, "S0 timeout select");
    cx.update(|window, _| assert!(window.try_find("countdown").is_some()));
    draw_until(cx, no_dialog);
    assert_eq!(
        proxy.answers(),
        [
            json!({ "value": "banana" }),
            json!({ "confirmed": true }),
            json!({ "value": "hello" }),
            json!({ "cancelled": true }),
        ]
    );
    // The command is done: its result is a notice, its status and widgets are gone.
    run_until(&store, cx, |store| store.session().unwrap().live.notices.len() == 3);
    cx.update(|window, _| assert!(!has(window, "s0 status text") && !has(window, "s0 below")));
}

#[gpui::test]
fn a_title_that_an_extension_sets_shows_what_is_in_it(cx: &mut TestAppContext) {
    let recording = Recording::with(
        "../../test/fixtures/extension-dialog.jsonl",
        "s0 title",
        "safe\u{202e}gnp\u{1b}[1m.exe",
    );
    let harness = Harness::start(&[recording.path()]);
    let conversation = &harness.conversations[0];
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, conversation.id());
    drop(harness.api.prompt(conversation.id(), conversation.prompt(), &[], None));
    dialog(cx, "S0 pick a fruit");
    assert_eq!(cx.window_title().as_deref(), Some("safe\\u{202e}gnp.exe"));
}

#[gpui::test]
fn dialogs_wait_in_order_and_an_answer_can_be_sent_again(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/dialogs.jsonl", "history"]);
    let proxy = Proxy::new(&harness);
    let conversation = &harness.conversations[0];
    drop(harness.api.prompt(conversation.id(), conversation.prompt(), &[], None));
    harness.wait_for(conversation.id(), |s| s.live.dialogs.len() == 4);
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    select(&store, cx, conversation.id());

    dialog(cx, "Which environment?");
    assert_eq!(toasts(cx), 0, "the snapshot's notices are history");
    cx.update(|window, _| assert!(has(window, "3 more waiting")));

    // Unanswered, it is there again when the conversation is.
    select(&store, cx, harness.conversations[1].id());
    draw_until(cx, no_dialog);
    select(&store, cx, conversation.id());
    dialog(cx, "Which environment?");

    proxy.refuse_answers(true);
    press(cx, "2");
    draw_until(cx, |window, cx| window.notifications(cx).len() == 1);
    dialog(cx, "Which environment?");
    proxy.refuse_answers(false);
    press(cx, "2");

    dialog(cx, "Run the migrations?");
    cx.update(|window, _| assert!(has(window, "2 more waiting")));
    click(cx, "no");

    dialog(cx, "Release name");
    click(cx, "cancel");

    dialog(cx, "Release notes");
    cx.update(|window, cx| {
        assert!(window.find_all("waiting").is_empty());
        window.press("cmd-down", cx);
        window.input("Faster", cx);
        window.click("submit", cx);
    });
    draw_until(cx, no_dialog);
    assert_eq!(
        proxy.answers(),
        [
            json!({ "value": "production" }),
            json!({ "confirmed": false }),
            json!({ "cancelled": true }),
            json!({ "value": "## Changes\n\n- Faster" }),
        ]
    );
}

#[gpui::test]
fn a_project_is_trusted_and_an_exited_agent_restarted(cx: &mut TestAppContext) {
    let harness = Harness::start(&["history"]);
    let projects = harness.conversations[0].cwd.rsplit_once('/').unwrap().0;
    let cwd = format!("{projects}/untrusted");
    fs::create_dir_all(format!("{cwd}/.pi")).unwrap();
    fs::write(format!("{cwd}/.pi/settings.json"), "{}").unwrap();
    let agent = futures_lite::future::block_on(harness.api.open_agent(&cwd)).unwrap();

    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, &agent.id);
    draw_until(cx, |window, _| window.try_find("trust-prompt").is_some());
    // Only its buttons answer, not keys typed as it appears.
    press(cx, "escape enter space");
    let pressed = Instant::now();
    run_until(&store, cx, |_| pressed.elapsed() > Duration::from_millis(500));
    let status = store.read_with(cx, |store, _| store.session().unwrap().agent.status.clone());
    assert_eq!(status, "awaiting_trust");
    cx.update(|window, cx| window.click("trust", cx));

    // The harness has no fixture for the folder, so pi exits.
    draw_until(cx, |window, _| has(window, "pi exited with code 1"));
    let agent_info = |store: &Store| store.session().unwrap().agent.clone();
    let exited = store.read_with(cx, |store, _| agent_info(store));
    assert!(exited.stderr_tail.iter().any(|line| line.contains("no fixture")), "{:?}", exited.stderr_tail);

    // Now it has one.
    let control = json!({ "fixture": fixture("dev/dialogs.jsonl"), "speed": 0 });
    fs::write(format!("{projects}/../../control/untrusted.json"), control.to_string()).unwrap();
    click(cx, "restart");
    // Real pi would have saved the decision: the fake one is asked about again.
    draw_until(cx, |window, _| window.try_find("trust-prompt").is_some());
    // The keyboard reaches "Don't trust" first.
    press(cx, "tab enter");
    run_until(&store, cx, |store| store.session().is_some_and(|s| s.agent.status == "ready"));
    draw_until(cx, |window, _| window.try_find("exited").is_none() && window.try_find("starting").is_none());
}

fn fixture(path: &str) -> String {
    format!("{}/{path}", env!("CARGO_MANIFEST_DIR"))
}

#[gpui::test]
fn retry_error_and_compaction(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/run-states.jsonl"]);
    let (api, id) = (&harness.api, harness.conversations[0].id());
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, id);

    send_prompt(&store, cx, id);
    draw_until(cx, |window, _| has(window, "Retrying 2/3 · 529 Overloaded"));
    cx.update(|window, _| assert!(window.try_find("countdown").is_some()));
    drop(api.abort(id));
    let failed = |window: &mut Window| window.try_find("run-error").is_some();
    draw_until(cx, |window, _| failed(window) && window.try_find("live-status").is_none());

    drop(api.compact(id, None));
    draw_until(cx, |window, _| has(window, "Compacting context") && !failed(window));
    drop(api.abort(id));
    draw_until(cx, |window, _| window.try_find("live-status").is_none());
}

#[gpui::test]
fn keys_meant_for_a_text_field_do_not_answer_a_dialog(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/dialogs.jsonl"]);
    let proxy = Proxy::new(&harness);
    let conversation = &harness.conversations[0];
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    select(&store, cx, conversation.id());
    type_text(cx, "mid");
    drop(harness.api.prompt(conversation.id(), conversation.prompt(), &[], None));
    dialog_comes_up(cx, "Which environment?");
    // Goes on for longer than the pause, without one.
    for _ in 0..4 {
        press(cx, "2 enter space");
        cx.executor().advance_clock(TYPING_PAUSE / 2);
        press(cx, "escape");
        cx.executor().advance_clock(TYPING_PAUSE / 2);
    }
    thread::sleep(Duration::from_millis(100));
    dialog_comes_up(cx, "Which environment?");
    assert!(proxy.answers().is_empty(), "{:?}", proxy.answers());
    dialog(cx, "Which environment?");
    press(cx, "2");

    // No text field had the focus: answered at once.
    dialog_comes_up(cx, "Run the migrations?");
    press(cx, "right enter");
    dialog_comes_up(cx, "Release name");
    // It takes text from the start, as the button it follows didn't.
    type_text(cx, "v1");
    press(cx, "enter");
    dialog(cx, "Release notes");
    press(cx, "escape");
    draw_until(cx, no_dialog);
    assert_eq!(
        proxy.answers(),
        [
            json!({ "value": "production" }),
            json!({ "confirmed": true }),
            json!({ "value": "v1" }),
            json!({ "cancelled": true }),
        ]
    );
}

#[gpui::test]
fn text_typed_on_into_a_dialog_is_left_out_and_what_it_has_is_kept(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/dialogs.jsonl", "history"]);
    let conversation = &harness.conversations[0];
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, conversation.id());
    drop(harness.api.prompt(conversation.id(), conversation.prompt(), &[], None));
    let live = harness.wait_for(conversation.id(), |s| s.live.dialogs.len() == 4).live;
    for dialog in &live.dialogs[..2] {
        drop(harness.api.answer_dialog(conversation.id(), dialog.id().unwrap(), DialogAnswer::Cancelled));
    }
    harness.wait_for(conversation.id(), |s| s.live.dialogs.len() == 2);
    let typed = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            let field = window.find_all_by_label("Release name").pop().unwrap();
            field.value().unwrap_or_default().to_string()
        })
    };
    dialog_comes_up(cx, "Release name");
    cx.simulate_input("ent");
    cx.simulate_keystrokes("enter");
    dialog(cx, "Release name");
    assert_eq!(typed(cx), "");
    cx.simulate_input("v1.2");
    assert_eq!(typed(cx), "v1.2");

    select(&store, cx, harness.conversations[1].id());
    draw_until(cx, no_dialog);
    select(&store, cx, conversation.id());
    dialog(cx, "Release name");
    assert_eq!(typed(cx), "v1.2");
    cx.simulate_input("!");
    assert_eq!(typed(cx), "v1.2!");
}

#[gpui::test]
fn escape_closes_what_is_over_a_question_first(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/dialogs.jsonl", "chat"]);
    let proxy = Proxy::new(&harness);
    let conversation = &harness.conversations[0];
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    select(&store, cx, conversation.id());
    click(cx, "session-menu");
    let has_menu = |window: &mut Window, _: &mut App| window.try_find("popup-menu").is_some();
    draw_until(cx, has_menu);
    drop(harness.api.prompt(conversation.id(), conversation.prompt(), &[], None));
    dialog(cx, "Which environment?");
    // The menu has the keys until it is closed.
    press(cx, "2 escape");
    draw_until(cx, |window, cx| !has_menu(window, cx));
    dialog(cx, "Which environment?");
    assert!(proxy.answers().is_empty());
    press(cx, "2");
    dialog(cx, "Run the migrations?");
    assert_eq!(proxy.answers(), [json!({ "value": "production" })]);
}

#[gpui::test]
fn a_question_takes_the_place_of_the_model_picker(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/dialogs.jsonl"]);
    let proxy = Proxy::new(&harness);
    let conversation = &harness.conversations[0];
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    select(&store, cx, conversation.id());
    click(cx, "model-picker");
    draw_until(cx, |window, _| window.try_find("command").is_some());
    drop(harness.api.prompt(conversation.id(), conversation.prompt(), &[], None));
    dialog_comes_up(cx, "Which environment?");
    // What is typed on is for the picker, which is gone with the composer.
    press(cx, "2 escape");
    dialog(cx, "Which environment?");
    assert!(proxy.answers().is_empty());
    press(cx, "2");
    dialog(cx, "Run the migrations?");
}
