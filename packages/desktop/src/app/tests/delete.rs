//! Deleting conversations: the one that was meant, and what is on screen after that.

use std::fs;
use std::path::Path;

use futures_lite::future::{block_on, poll_once};
use gpui_kit::test::TestEventExt as _;
use gpui_kit::{MouseButton, Role};
use pi_code_client::overview::Row;
use pi_code_client::protocol::{AgentInfo, SidebarPatch};

use super::proxy::Proxy;
use super::session::{choose_in_menu, record_notifications, was_notified};
use super::*;
use crate::store::DeleteTarget;
use crate::views::{TYPING_PAUSE, delete_dialog};

fn target(store: &Entity<Store>, cx: &mut VisualTestContext, key: &str) -> DeleteTarget {
    store.read_with(cx, |store, _| store.delete_target(store.overview().row(key).expect(key)).unwrap())
}

fn is_ending(store: &Store, key: &str) -> bool {
    store.is_ending(store.overview().row(key).expect(key))
}

/// Neither a conversation nor one that was closed.
fn is_at_start(store: &Store) -> bool {
    store.conversation.is_none() && store.closed.is_none()
}

#[gpui::test]
fn one_on_screen_leaves_the_start_screen_when_the_stream_tells_first(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let proxy = Proxy::new(&harness);
    let [first, second] = [0, 1].map(|ix| &harness.conversations[ix]);
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    select(&store, cx, first.id());
    let asked = target(&store, cx, first.id());
    proxy.hold_answers(Some("DELETE"));
    let mut deleted = store.update(cx, |store, cx| store.delete(&asked, cx));
    assert!(store.read_with(cx, |store, _| is_ending(store, first.id()) && !is_ending(store, second.id())));
    run_until(&store, cx, |store| !store.agents.contains_key(first.id()));
    assert!(store.read_with(cx, |store, _| is_at_start(store)));
    // Asked again, nothing more is sent.
    drop(store.update(cx, |store, cx| store.delete(&asked, cx)));
    proxy.hold_answers(None);
    wait(cx, |_| block_on(poll_once(&mut deleted)).is_some());
    assert!(!first.has_file() && second.has_file());
    assert!(store.read_with(cx, |store, _| is_at_start(store)));
    assert_eq!(proxy.requests("DELETE").len(), 1);
}

#[gpui::test]
fn one_on_screen_leaves_the_start_screen_when_the_answer_comes_first(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let proxy = Proxy::new(&harness);
    let conversation = &harness.conversations[0];
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    select(&store, cx, conversation.id());
    proxy.stall_after(Some("\"type\":\"sidebar\""));
    block_on(harness.api.patch_sidebar(&SidebarPatch::collapse(&conversation.cwd, true))).unwrap();
    run_until(&store, cx, |_| proxy.is_stalled());
    let asked = target(&store, cx, conversation.id());
    drop(store.update(cx, |store, cx| store.delete(&asked, cx)));
    run_until(&store, cx, is_at_start);
    assert!(store.read_with(cx, |store, _| store.agents.contains_key(conversation.id())));
    proxy.stall_after(None);
    run_until(&store, cx, |store| store.agents.is_empty());
    assert!(store.read_with(cx, |store, _| is_at_start(store)));
}

#[gpui::test]
fn one_that_cannot_be_deleted_is_left_as_the_server_has_it(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let proxy = Proxy::new(&harness);
    let [first, second] = [0, 1].map(|ix| &harness.conversations[ix]);
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    select(&store, cx, first.id());
    // Refused before anything was done.
    proxy.fail(Some("DELETE"));
    let asked = target(&store, cx, first.id());
    drop(store.update(cx, |store, cx| store.delete(&asked, cx)));
    run_until(&store, cx, |store| !is_ending(store, first.id()));
    assert!(store.read_with(cx, |store, _| store.is_open(first.id()) && store.closed.is_none()));
    proxy.fail(None);

    // Its agent is stopped, but the file isn't a session that pi lists.
    fs::write(&first.session_file, "something else\n").unwrap();
    proxy.hold_answers(Some("DELETE"));
    drop(store.update(cx, |store, cx| store.delete(&asked, cx)));
    run_until(&store, cx, |store| !store.agents.contains_key(first.id()));
    assert!(store.read_with(cx, |store, _| is_at_start(store)));
    proxy.hold_answers(None);
    run_until(&store, cx, |store| store.closed.is_some());
    assert!(first.has_file());

    // The same for one that the user has left by then.
    select(&store, cx, second.id());
    fs::write(&second.session_file, "something else\n").unwrap();
    proxy.hold_answers(Some("DELETE"));
    let asked = target(&store, cx, second.id());
    let mut deleted = store.update(cx, |store, cx| store.delete(&asked, cx));
    run_until(&store, cx, |store| store.agents.is_empty());
    let is_other_closed = |store: &Store| store.closed.as_ref().is_some_and(|closed| closed.agent == "other");
    store.update(cx, |store, cx| store.select("other".into(), cx));
    run_until(&store, cx, is_other_closed);
    proxy.hold_answers(None);
    wait(cx, |_| block_on(poll_once(&mut deleted)).is_some());
    assert!(store.read_with(cx, |store, _| is_other_closed(store)));
}

#[gpui::test]
fn what_was_asked_about_is_deleted_whatever_its_agent_has_by_then(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let [first, second] = [0, 1].map(|ix| &harness.conversations[ix]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, first.id());
    let asked = target(&store, cx, first.id());
    // The agent goes to a new session.
    block_on(harness.api.new_session(first.id())).unwrap();
    let moved = |store: &Store| {
        let file = store.session_file(first.id());
        file.is_some_and(|file| *file != first.session_file)
    };
    run_until(&store, cx, moved);
    drop(store.update(cx, |store, cx| store.delete(&asked, cx)));
    run_until(&store, cx, |store| !store.sessions.contains_key(&first.session_file));
    assert!(!first.has_file() && second.has_file());
    // It runs on, on screen.
    assert!(store.read_with(cx, |store, _| store.is_open(first.id()) && moved(store)));
    assert_eq!(harness.snapshot(first.id()).agent.status, "ready");
}

#[gpui::test]
fn a_row_asks_about_the_session_it_was_drawn_with(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let [first, second] = [0, 1].map(|ix| &harness.conversations[ix]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    let drawn = store.read_with(cx, |store, _| store.overview().row(first.id()).unwrap().clone());
    block_on(harness.api.new_session(first.id())).unwrap();
    let file = |store: &Store| store.agents[first.id()].session_file.clone();
    run_until(&store, cx, |store| file(store).is_some_and(|file| file != first.session_file));
    let asked = store.read_with(cx, |store, _| store.delete_target(&drawn));
    assert_eq!(asked, Some(DeleteTarget::session(&first.session_file)));
    drop(store.update(cx, |store, cx| store.delete(&asked.unwrap(), cx)));
    wait(cx, |_| !first.has_file());
    run_until(&store, cx, Store::is_idle);
    assert!(store.read_with(cx, |store, _| store.agents.contains_key(first.id())) && second.has_file());

    // Drawn without one, it doesn't say which it was.
    let mut drawn = Row::clone(&drawn);
    drawn.session_file = None;
    assert_eq!(store.read_with(cx, |store, _| store.delete_target(&drawn)), None);
}

#[gpui::test]
fn one_that_is_gone_takes_nothing_with_it(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:3"]);
    let proxy = Proxy::new(&harness);
    let [first, second, third] = [0, 1, 2].map(|ix| &harness.conversations[ix]);
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    let asked = target(&store, cx, second.id());
    block_on(harness.api.delete_session(&second.session_file)).unwrap();
    run_until(&store, cx, |store| store.agents.len() == 2);
    let mut deleted = store.update(cx, |store, cx| store.delete(&asked, cx));
    wait(cx, |_| block_on(poll_once(&mut deleted)).is_some());
    assert!(first.has_file() && third.has_file());
    assert_eq!(store.read_with(cx, |store, _| store.agents.len()), 2);
}

#[gpui::test]
fn the_draft_of_a_deleted_conversation_goes_with_it(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let [first, second] = [0, 1].map(|ix| &harness.conversations[ix]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, second.id());
    type_text(cx, "kept");
    select(&store, cx, first.id());
    type_text(cx, "dropped");
    let asked = target(&store, cx, first.id());
    drop(store.update(cx, |store, cx| store.delete(&asked, cx)));
    run_until(&store, cx, |store| store.agents.len() == 1);
    // Another conversation brings a new list of agents.
    select(&store, cx, second.id());
    let has_draft = |store: &Store, cx: &gpui_kit::App| store.drafts.read(cx).get(first.id()).is_some();
    wait(cx, |cx| store.read_with(cx, |store, cx| !has_draft(store, cx)));
    assert_eq!(draft_text(&store, cx), "kept");
}

// ---------------------------------------------------------------------------
// The dialog

/// Asks whether to delete the conversation at `key`, as its row does.
fn ask(store: &Entity<Store>, cx: &mut VisualTestContext, key: &str) {
    let asked = target(store, cx, key);
    let title = store.read_with(cx, |store, _| store.overview().row(key).unwrap().title.to_string());
    cx.update(|window, cx| delete_dialog::confirm(asked, title.into(), store, window, cx));
}

/// The titles of the questions that wait, the last one on top.
fn questions(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        let questions = window.find_all_by_role(Role::AlertDialog);
        questions.iter().filter_map(|question| Some(question.label()?.to_owned())).collect()
    })
}

/// Waits until the question titled `title` is on top.
#[track_caller]
pub fn asks(cx: &mut VisualTestContext, title: &str) {
    wait(cx, |cx| questions(cx).last().is_some_and(|question| question == title));
}

/// Waits until it is, and can be confirmed.
#[track_caller]
pub fn can_confirm(cx: &mut VisualTestContext, title: &str) {
    asks(cx, title);
    cx.executor().advance_clock(TYPING_PAUSE);
    wait(cx, |cx| confirms(cx).last().is_some_and(|confirm| confirm.disabled() != Some(true)));
}

/// Waits until no question does.
#[track_caller]
pub fn asks_nothing(cx: &mut VisualTestContext) {
    wait(cx, |cx| questions(cx).is_empty());
}

/// The buttons that confirm the questions that wait.
fn confirms(cx: &mut VisualTestContext) -> Vec<gpui_kit::test::ElementSnapshot> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.find_all("confirm")
    })
}

/// Confirms the question titled `title`, once it is on top and can be.
#[track_caller]
pub fn confirm(cx: &mut VisualTestContext, title: &str) {
    can_confirm(cx, title);
    click_confirm(cx);
}

/// Clicks the button that confirms what is on top.
pub fn click_confirm(cx: &mut VisualTestContext) {
    let button = confirms(cx).last().expect("a question waits").bounds().center();
    cx.simulate_click(button, Default::default());
}

#[gpui::test]
fn the_one_asked_about_is_deleted_whatever_happens_meanwhile(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:3"]);
    let proxy = Proxy::new(&harness);
    let [first, second, third] = [0, 1, 2].map(|ix| &harness.conversations[ix]);
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    select(&store, cx, second.id());
    ask(&store, cx, second.id());
    asks(cx, "Delete Question 2?");
    assert!(shows(cx, "It moves to the Trash, and pi stops if it's running."));

    // Another comes first in the list, and another is on screen.
    let order = |store: &Store| -> Vec<String> {
        store.overview().running.iter().map(|listed| listed.row.key.to_string()).collect()
    };
    let before = store.read_with(cx, |store, _| order(store));
    drop(harness.api.prompt(third.id(), "Go", &[], None));
    run_until(&store, cx, |store| order(store)[0] == third.id() && order(store) != before);
    select(&store, cx, first.id());
    confirm(cx, "Delete Question 2?");
    run_until(&store, cx, |store| !store.agents.contains_key(second.id()) && store.agents.len() == 2);
    wait(cx, |_| !second.has_file());
    assert!(first.has_file() && third.has_file());
    assert!(store.read_with(cx, |store, _| store.is_open(first.id()) && store.closed.is_none()));
    let sent = format!("DELETE /api/sessions {{\"file\":\"{}\"}}", second.session_file);
    assert_eq!(proxy.requests("DELETE"), [sent]);
    asks_nothing(cx);
}

#[gpui::test]
fn one_deleted_elsewhere_while_asked_takes_nothing_with_it(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2", "past-session:2"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    record_notifications(cx);
    let [first, second, past, other] = [0, 1, 2, 3].map(|ix| &harness.conversations[ix]);
    for (key, gone) in [(second.id(), second), (past.session_file.as_str(), past)] {
        ask(&store, cx, key);
        block_on(harness.api.delete_session(&gone.session_file)).unwrap();
        run_until(&store, cx, |store| store.overview().row(key).is_none());
        let title = questions(cx).pop().unwrap();
        confirm(cx, &title);
        wait(cx, |cx| questions(cx).is_empty() && store.read_with(cx, |store, _| store.is_idle()));
        assert!(first.has_file() && other.has_file());
    }
    assert!(store.read_with(cx, |store, _| store.agents.contains_key(first.id())));
    assert!(cx.shown_system_notifications().is_empty());
}

#[gpui::test]
fn an_agent_at_another_session_by_then_keeps_that(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let first = &harness.conversations[0];
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, first.id());
    ask(&store, cx, first.id());
    let entry = harness.snapshot(first.id()).transcript.entries[0].id.clone();
    block_on(harness.api.fork(first.id(), &entry)).unwrap();
    let forked = |store: &Store| {
        store.session_file(first.id()).filter(|file| **file != first.session_file).map(str::to_owned)
    };
    run_until(&store, cx, |store| forked(store).is_some());
    let fork = store.read_with(cx, |store, _| forked(store)).unwrap();
    confirm(cx, "Delete Question 1?");
    wait(cx, |_| !first.has_file());
    run_until(&store, cx, Store::is_idle);
    assert!(Path::new(&fork).exists() && harness.conversations[1].has_file());
    assert!(store.read_with(cx, |store, _| store.is_open(first.id())));
    assert_eq!(harness.snapshot(first.id()).agent.session_file, Some(fork));
}

#[gpui::test]
fn one_asked_about_before_its_session_was_known_is_closed(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let chat = &harness.conversations[0];
    let (store, cx) = open_listed(harness.api.clone(), cx);
    let agent = block_on(harness.api.open_agent(&chat.cwd)).unwrap();
    assert_eq!((&agent.session_file, &agent.session_id), (&None, &None));
    cx.update(|window, cx| {
        delete_dialog::confirm(DeleteTarget::agent(&agent), "New conversation".into(), &store, window, cx);
    });
    harness.wait_for(&agent.id, |s| s.agent.status == "ready");
    drop(harness.api.prompt(&agent.id, "Written meanwhile", &[], None));
    let is_listed =
        |store: &Store| store.session_file(&agent.id).is_some_and(|f| store.sessions.contains_key(f));
    run_until(&store, cx, is_listed);
    let file = store.read_with(cx, |store, _| store.session_file(&agent.id).unwrap().to_owned());
    confirm(cx, "Delete New conversation?");
    run_until(&store, cx, |store| !store.agents.contains_key(&agent.id) && store.is_idle());
    assert!(Path::new(&file).exists() && chat.has_file());
}

#[gpui::test]
fn one_without_a_file_is_only_deleted_while_its_agent_is_at_it(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let proxy = Proxy::new(&harness);
    let chat = &harness.conversations[0];
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    let mut agent = store.read_with(cx, |store, _| store.agents[chat.id()].clone());
    agent.session_file = None;
    let title = "Question 1";
    let ask = |cx: &mut VisualTestContext, agent: &AgentInfo| {
        let target = DeleteTarget::agent(agent);
        cx.update(|window, cx| delete_dialog::confirm(target, title.into(), &store, window, cx));
    };
    ask(cx, &agent);
    block_on(harness.api.new_session(chat.id())).unwrap();
    run_until(&store, cx, |store| store.agents[chat.id()].session_id != agent.session_id);
    confirm(cx, "Delete Question 1?");
    asks_nothing(cx);
    assert!(proxy.requests("DELETE").is_empty());

    agent.session_id = store.read_with(cx, |store, _| store.agents[chat.id()].session_id.clone());
    ask(cx, &agent);
    confirm(cx, "Delete Question 1?");
    run_until(&store, cx, |store| store.agents.is_empty() && store.is_idle());
    assert!(chat.has_file());
}

#[gpui::test]
fn two_questions_are_each_about_their_own_and_ask_once(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:3"]);
    let proxy = Proxy::new(&harness);
    let [first, second, third] = [0, 1, 2].map(|ix| &harness.conversations[ix]);
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    proxy.hold(Some("DELETE"));
    ask(&store, cx, first.id());
    ask(&store, cx, second.id());
    can_confirm(cx, "Delete Question 2?");
    // A double click, before the window is drawn again.
    let button = confirms(cx).last().unwrap().bounds().center();
    cx.update(|window, cx| {
        for _ in 0..2 {
            window.pointer_down(button, MouseButton::Left, cx);
            window.pointer_up(button, MouseButton::Left, cx);
        }
    });
    asks(cx, "Delete Question 1?");
    assert!(store.read_with(cx, |store, _| is_ending(store, second.id()) && !is_ending(store, first.id())));
    // The same one again, while its deletion is on its way.
    ask(&store, cx, second.id());
    confirm(cx, "Delete Question 2?");
    confirm(cx, "Delete Question 1?");
    asks_nothing(cx);
    wait(cx, |_| proxy.requests("DELETE").len() == 2);
    assert!([first, second, third].iter().all(|conversation| conversation.has_file()));
    proxy.hold(None);
    run_until(&store, cx, |store| store.agents.len() == 1 && store.is_idle());
    assert!(!first.has_file() && !second.has_file() && third.has_file());
    assert_eq!(proxy.requests("DELETE").len(), 2);
}

#[gpui::test]
fn a_question_waits_again_once_nothing_is_over_it(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let proxy = Proxy::new(&harness);
    let [first, second] = [0, 1].map(|ix| &harness.conversations[ix]);
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    ask(&store, cx, first.id());
    can_confirm(cx, "Delete Question 1?");
    ask(&store, cx, second.id());
    can_confirm(cx, "Delete Question 2?");
    // One is a bit lower than the other.
    let buttons = confirms(cx);
    let on_both = buttons[0].bounds().intersect(&buttons[1].bounds()).center();
    assert!(buttons.iter().all(|button| button.bounds().contains(&on_both)));
    // A double click, with the window drawn between the two.
    for _ in 0..2 {
        cx.simulate_click(on_both, Default::default());
        asks(cx, "Delete Question 1?");
    }
    cx.executor().advance_clock(TYPING_PAUSE / 2);
    click_confirm(cx);
    asks(cx, "Delete Question 1?");
    wait(cx, |_| proxy.requests("DELETE").len() == 1);
    // Nor does what closes another dialog confirm it.
    can_confirm(cx, "Delete Question 1?");
    press(cx, "cmd-k h");
    wait(cx, |cx| shows(cx, "Keyboard shortcuts: ⌘K H"));
    press(cx, "escape");
    click_confirm(cx);
    asks(cx, "Delete Question 1?");
    assert!(first.has_file() && proxy.requests("DELETE").len() == 1);
    confirm(cx, "Delete Question 1?");
    asks_nothing(cx);
    wait(cx, |_| proxy.requests("DELETE").len() == 2);
}

#[gpui::test]
fn why_it_cannot_be_deleted_is_told(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let proxy = Proxy::new(&harness);
    let [first, second] = [0, 1].map(|ix| &harness.conversations[ix]);
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    record_notifications(cx);
    select(&store, cx, first.id());
    proxy.fail(Some("DELETE"));
    ask(&store, cx, first.id());
    confirm(cx, "Delete Question 1?");
    wait(cx, |cx| was_notified(cx, "git failed:\nno luck"));
    assert!(first.has_file() && store.read_with(cx, |store, _| store.is_open(first.id())));
    proxy.fail(None);

    // The server doesn't know the file as a session.
    fs::write(&first.session_file, "something else\n").unwrap();
    ask(&store, cx, first.id());
    confirm(cx, "Delete Question 1?");
    let refusal = format!(
        "the conversation was stopped but its file was kept: {} is outside pi's sessions folder or not a \
         listed session",
        first.session_file
    );
    wait(cx, |cx| was_notified(cx, &refusal));
    assert!(first.has_file() && second.has_file());
}

#[gpui::test]
fn what_is_pressed_as_it_opens_does_not_answer_it(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let proxy = Proxy::new(&harness);
    let id = harness.conversations[0].id();
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    select(&store, cx, id);
    type_text(cx, "in the middle of");
    // Before it is first drawn, and for longer than the pause, without one.
    ask(&store, cx, id);
    cx.update(|window, cx| {
        window.press("enter", cx);
        window.press("space", cx);
    });
    for _ in 0..4 {
        asks(cx, "Delete Question 1?");
        press(cx, "enter space a");
        click_confirm(cx);
        cx.executor().advance_clock(TYPING_PAUSE / 2);
        cx.run_until_parked();
    }
    asks(cx, "Delete Question 1?");
    // The focus comes to Cancel.
    can_confirm(cx, "Delete Question 1?");
    press(cx, "enter");
    asks_nothing(cx);

    ask(&store, cx, id);
    asks(cx, "Delete Question 1?");
    press(cx, "escape");
    asks_nothing(cx);
    assert!(proxy.requests("DELETE").is_empty() && harness.conversations[0].has_file());
    assert_eq!(draft_text(&store, cx), "in the middle of");

    // With the keyboard alone.
    ask(&store, cx, id);
    can_confirm(cx, "Delete Question 1?");
    press(cx, "tab enter");
    run_until(&store, cx, |store| !store.agents.contains_key(id));
    assert_eq!(proxy.requests("DELETE").len(), 1);
}

#[gpui::test]
fn a_title_can_be_anything(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    let titles = [
        ("two\nlines", "Delete two\\u{a}lines?".to_owned()),
        ("safe\u{202e}gnp.exe", "Delete safe\\u{202e}gnp.exe?".to_owned()),
        (&"long ".repeat(4000), format!("Delete {}…?", "long ".repeat(32))),
        (&"W".repeat(20_000), format!("Delete {}…?", "W".repeat(160))),
    ];
    for (title, expected) in titles {
        let target = DeleteTarget::session("/nowhere");
        cx.update(|window, cx| {
            delete_dialog::confirm(target, title.to_owned().into(), &store, window, cx);
        });
        can_confirm(cx, &expected);
        let (surface, button, text) = cx.update(|window, _| {
            let text = window.find_by_label("It moves to the Trash, and pi stops if it's running.");
            (window.find("surface").bounds(), window.find("confirm").bounds(), text.bounds())
        });
        assert!(surface.contains(&button.center()) && surface.contains(&text.center()));
        assert!(text.bottom() <= button.top(), "{text:?} {button:?}");
        press(cx, "escape");
        asks_nothing(cx);
    }
}

#[gpui::test]
fn the_session_menu_deletes_the_one_on_screen(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let [first, second] = [0, 1].map(|ix| &harness.conversations[ix]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, second.id());
    choose_in_menu(cx, "Delete conversation");
    // Also one that has nothing to lose.
    confirm(cx, "Delete Question 2?");
    run_until(&store, cx, |store| is_at_start(store) && store.is_idle());
    assert!(first.has_file() && !second.has_file());
    assert!(shows(cx, "New conversation"));
}
