//! What the window's areas do together: questions and the composer, Escape, slash commands, drafts,
//! and notifications.

use super::dialogs::{dialog, draw_until, no_dialog};
use super::sessions::{click, has_dialog};
use super::*;
use crate::store::Connection;

fn picker_is_open(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, _| window.try_find("command").is_some())
}

#[gpui::test]
fn questions_take_the_composers_place_and_give_it_back(cx: &mut TestAppContext) {
    let harness = Harness::start(&["extension-dialog", "short-answer"]);
    let [id, other] = [0, 1].map(|i| harness.conversations[i].id());
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, id);
    type_text(cx, "mine");
    send_prompt(&store, cx, id);

    // The extension replaces the draft, then asks. The text doesn't take the focus from the question.
    dialog(cx, "S0 pick a fruit");
    assert_eq!(draft_text(&store, cx), "s0 editor text");
    assert!(!shows(cx, "Message"));
    cx.update(|window, _| assert_eq!(window.find("session-menu").disabled(), Some(true)));
    press(cx, "down enter");
    dialog(cx, "S0 confirm?");
    press(cx, "right enter");
    dialog(cx, "S0 input");
    type_text(cx, "hello");
    press(cx, "enter");
    dialog(cx, "S0 editor");

    // Behind a modal dialog, a question waits for the focus until that one is closed.
    click(cx, "New conversation");
    wait(cx, has_dialog);
    press(cx, "escape");
    wait(cx, |cx| !has_dialog(cx));
    dialog(cx, "S0 editor");
    press(cx, "escape");
    dialog(cx, "S0 timeout select");
    draw_until(cx, no_dialog);

    assert!(shows(cx, "Message"));
    type_text(cx, "!");
    assert_eq!(draft_text(&store, cx), "s0 editor text!");
    // The text is applied once: the conversation's next snapshot still has the request.
    select(&store, cx, other);
    select(&store, cx, id);
    assert_eq!(draft_text(&store, cx), "s0 editor text!");
}

#[gpui::test]
fn escape_closes_a_popup_before_it_stops_the_run(cx: &mut TestAppContext) {
    let harness = Harness::start(&["abort"]);
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, harness.conversations[0].id());
    type_text(cx, "Go");
    press(cx, "enter");
    run_until(&store, cx, is_running);

    // Typing and its keys stay in the picker's field, whose text goes with the first Escape.
    cx.update(|window, cx| window.click("model-picker", cx));
    wait(cx, picker_is_open);
    type_text(cx, "son");
    press(cx, "enter escape escape");
    wait(cx, |cx| !picker_is_open(cx));
    assert!(store.read_with(cx, |store, _| is_running(store)));
    assert_eq!(draft_text(&store, cx), "");

    type_text(cx, "/qui");
    wait(cx, |cx| shows(cx, "/quit"));
    press(cx, "escape");
    assert!(!shows(cx, "/quit"));
    assert!(store.read_with(cx, |store, _| is_running(store)));

    press(cx, "escape");
    run_until(&store, cx, |store| !is_running(store));
    assert_eq!(draft_text(&store, cx), "/qui");
}

/// Types a slash command and runs it from the completions.
fn run_command(cx: &mut VisualTestContext, command: &str) {
    type_text(cx, command);
    wait(cx, |cx| shows(cx, command));
    press(cx, "enter");
}

#[gpui::test]
fn slash_commands_open_what_the_menus_do(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/session.jsonl", "past-session"]);
    let id = harness.conversations[0].id();
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, id);

    for command in ["/session", "/fork"] {
        run_command(cx, command);
        wait(cx, has_dialog);
        press(cx, "escape");
        wait(cx, |cx| !has_dialog(cx));
    }
    // Those that take an argument are completed with a space first.
    for command in ["/model", "/thinking"] {
        run_command(cx, command);
        press(cx, "enter");
        wait(cx, picker_is_open);
        wait(cx, |cx| shows(cx, "Claude Sonnet 4.5") && shows(cx, "high"));
        press(cx, "escape");
        wait(cx, |cx| !picker_is_open(cx));
    }
    run_command(cx, "/name");
    press(cx, "enter");
    wait(cx, has_dialog);
    assert!(shows(cx, "Session name"));
    press(cx, "escape");
    wait(cx, |cx| !has_dialog(cx));

    // Each gave the focus back to the composer.
    wait(cx, |cx| shows(cx, "Walk me through p-2, p-2, Closed"));
    run_command(cx, "/resume");
    wait(cx, has_dialog);
    type_text(cx, "walk me");
    press(cx, "enter");
    let past = &harness.conversations[1].session_file;
    run_until(&store, cx, |store| {
        store.session().is_some_and(|s| s.is_ready() && s.agent.session_file.as_ref() == Some(past))
    });
    type_text(cx, "next");
    assert_eq!(draft_text(&store, cx), "next");
}

#[gpui::test]
fn a_new_conversation_is_ready_to_type_in(cx: &mut TestAppContext) {
    let harness = Harness::start(&["past-session", "short-answer"]);
    let (store, cx) = open_window(&harness, cx);
    click(cx, "New conversation");
    // In the dialog, over the one in the sidebar.
    wait(cx, |cx| cx.update(|window, _| window.find_all_by_label("p-1").len() == 2));
    press(cx, "enter");
    run_until(&store, cx, |store| store.session().is_some_and(|s| s.is_ready()));
    wait(cx, |cx| !has_dialog(cx));
    type_text(cx, "Go");
    assert_eq!(draft_text(&store, cx), "Go");
}

#[gpui::test]
fn an_empty_conversation_has_its_composer_in_the_middle(cx: &mut TestAppContext) {
    let harness = Harness::start(&["short-answer"]);
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, harness.conversations[0].id());
    let place = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.find_by_label("Message").bounds().center().y / window.viewport_size().height
        })
    };
    assert!((0.4..0.6).contains(&place(cx)));
    type_text(cx, "Go");
    press(cx, "enter");
    run_until(&store, cx, |store| !store.session().unwrap().transcript.entries.is_empty());
    assert!(place(cx) > 0.8);
}

#[gpui::test]
fn a_draft_goes_with_its_agent(cx: &mut TestAppContext) {
    let harness = Harness::start(&["history", "past-session"]);
    let past = &harness.conversations[1].session_file;
    let kept = harness.conversations[0].id();
    let (store, cx) = open_window(&harness, cx);
    let is_past_open = |store: &Store| {
        store.session().is_some_and(|s| s.is_ready() && s.agent.session_file.as_ref() == Some(past))
    };
    select(&store, cx, kept);
    type_text(cx, "kept");
    click(cx, "Walk me through p-2, Closed");
    run_until(&store, cx, is_past_open);
    let closed = store.read_with(cx, |store, _| store.session().unwrap().agent.id.clone());
    type_text(cx, "dropped");
    assert_eq!(draft_text(&store, cx), "dropped");

    // Closed by another client, then resumed: another agent, without the draft.
    drop(harness.api.close_agent(&closed));
    run_until(&store, cx, |store| store.conversation.is_none());
    click(cx, "Walk me through p-2, Closed");
    run_until(&store, cx, is_past_open);
    assert_eq!(draft_text(&store, cx), "");
    // Opening it brought a new list of agents, without the closed one.
    run_until(&store, cx, |store| store.agents.len() == 2);
    wait(cx, |cx| store.read_with(cx, |store, cx| store.drafts.read(cx).get(&closed).is_none()));

    select(&store, cx, kept);
    assert_eq!(draft_text(&store, cx), "kept");
}

#[gpui::test]
fn opening_a_conversation_withdraws_its_notification(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/dialogs.jsonl", "history"]);
    let [asking, other] = [0, 1].map(|i| harness.conversations[i].id());
    cx.update(|cx| cx.set_app_identity("test", "Test"));
    let (store, cx) = open_window(&harness, cx);
    cx.update(|window, _| window.activate_window());
    select(&store, cx, other);
    // What the first list of agents says is old news.
    run_until(&store, cx, |store| store.connection == Connection::Live);
    send_prompt(&store, cx, asking);
    wait(cx, |cx| !cx.delivered_system_notifications().is_empty());

    // The question keeps the agent's attention, but the user sees it.
    select(&store, cx, asking);
    wait(cx, |cx| cx.delivered_system_notifications().is_empty());
    dialog(cx, "Which environment?");
    assert_eq!(store.read_with(cx, |store, _| attention(store, asking).to_owned()), "input");
}

#[gpui::test]
fn the_sidebar_says_when_the_server_is_gone(cx: &mut TestAppContext) {
    let mut harness = Harness::start(&["history"]);
    let (_, cx) = open_window(&harness, cx);
    wait(cx, |cx| shows(cx, "Connected"));
    harness.stop();
    wait(cx, |cx| shows(cx, "Reconnecting"));
}
