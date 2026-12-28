//! The commands, whatever runs them, and the keys that do: what is taken from the window, and what isn't.

use std::cell::Cell;
use std::rc::Rc;

use futures_lite::future::block_on;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::AnyInputState;
use gpui_kit::{EntityInputHandler as _, Keystroke, Role};

use super::dialogs::dialog;
use super::proxy::Proxy;
use super::sessions::{click, has_dialog};
use super::*;
use crate::app::Quit;
use crate::commands::{self, Command};
use crate::keymap::Physical;
use crate::macos::PRESSED;
use crate::views::Keyboard;

const PENDING: &str = "⌘K … Esc to cancel";
/// The key codes of macOS.
const B: u16 = 11;
const K: u16 = 40;

/// Presses a key as macOS tells of it, or has it repeat.
pub fn press_key(cx: &mut VisualTestContext, keys: &str, code: u16, is_held: bool) {
    PRESSED.set(Some((Physical { code, shift: false }, is_held)));
    press(cx, keys);
    PRESSED.set(None);
}

/// What the pill says.
pub fn sign(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.try_find("shortcut-sign").and_then(|sign| Some(sign.label()?.to_owned()))
    })
}

fn has_help(cx: &mut VisualTestContext) -> bool {
    wait_for_motion(cx);
    shows(cx, "Toggle sidebar: ⌘K B, ⌘B")
}

/// Dialogs come and go over a moment.
fn wait_for_motion(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.executor().advance_clock(Duration::from_millis(400));
        cx.run_until_parked();
        cx.update(|window, cx| window.render_frame(cx));
    }
}

fn sidebar_is_open(store: &Entity<Store>, cx: &mut VisualTestContext) -> bool {
    store.read_with(cx, |store, _| store.sidebar_open)
}

fn run(cx: &mut VisualTestContext, command: Command) {
    cx.update(|window, cx| commands::run(command, window, cx));
    cx.run_until_parked();
}

fn is_available(cx: &mut VisualTestContext, command: Command) -> bool {
    cx.update(|_, cx| commands::is_available(command, cx))
}

#[gpui::test]
fn command_q_quits_whatever_has_the_focus(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    let quits = Rc::new(Cell::new(0));
    // It is asked before the app's own, whose `quit` does nothing in tests.
    cx.update(|_, cx| {
        let quits = quits.clone();
        cx.on_action(move |_: &Quit, _| quits.set(quits.get() + 1));
    });
    press(cx, "cmd-q");
    assert_eq!(quits.get(), 1, "without a conversation");
    select(&store, cx, harness.conversations[0].id());
    type_text(cx, "a draft");
    press(cx, "cmd-q");
    assert_eq!((quits.get(), draft_text(&store, cx).as_str()), (2, "a draft"), "in the composer");
    for command in [Command::SearchOrJump, Command::KeyboardShortcuts] {
        run(cx, command);
        assert!(has_dialog(cx));
        press(cx, "cmd-q");
        press(cx, "escape");
        wait_for_motion(cx);
    }
    assert_eq!(quits.get(), 4, "in a dialog");
}

#[gpui::test]
fn stepping_goes_around_the_running_conversations_of_the_folder(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:4", "chat"]);
    let ids: Vec<&str> = harness.conversations.iter().map(|c| c.id()).collect();
    // One in the middle doesn't run.
    block_on(harness.api.close_agent(ids[1])).unwrap();
    let (store, cx) = open_listed(harness.api.clone(), cx);
    // Without a conversation there is no folder to step in.
    run(cx, Command::NextConversation);
    assert!(store.read_with(cx, |store, _| store.conversation.is_none()));
    assert!(!is_available(cx, Command::NextConversation));

    select(&store, cx, ids[0]);
    assert!(is_available(cx, Command::NextConversation));
    let mut step = |command, expected| {
        run(cx, command);
        assert_eq!(
            store.read_with(cx, |store, _| open_id(store).map(str::to_owned)).as_deref(),
            Some(expected)
        );
    };
    step(Command::NextConversation, ids[2]);
    step(Command::NextConversation, ids[3]);
    step(Command::NextConversation, ids[0]);
    step(Command::PreviousConversation, ids[3]);
    step(Command::PreviousConversation, ids[2]);
    // Alone in its folder, it stays.
    select(&store, cx, ids[4]);
    run(cx, Command::NextConversation);
    assert!(store.read_with(cx, |store, _| store.is_open(ids[4]) && store.opening().is_none()));
    assert!(!is_available(cx, Command::PreviousConversation));
}

#[gpui::test]
fn stepping_from_one_that_exited_goes_to_an_end(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:3"]);
    let ids = [0, 1, 2].map(|ix| harness.conversations[ix].id());
    drop(harness.api.prompt(ids[1], "crash", &[], None));
    harness.wait_for(ids[1], |s| s.agent.status == "exited");
    let (store, cx) = open_listed(harness.api.clone(), cx);
    for (command, expected) in [(Command::NextConversation, 0), (Command::PreviousConversation, 2)] {
        select(&store, cx, ids[1]);
        run(cx, command);
        assert!(store.read_with(cx, |store, _| store.is_open(ids[expected])));
    }
    // Nothing was started.
    assert_eq!(harness.snapshot(ids[1]).agent.status, "exited");
}

#[gpui::test]
fn a_position_is_that_of_a_running_conversation(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout", "chat:2"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    // Whatever their folder, the one prompted last first.
    let running = store.read_with(cx, |store, _| {
        let overview = store.overview();
        overview.running.iter().map(|listed| listed.row.key.to_string()).collect::<Vec<_>>()
    });
    assert_eq!(running.len(), 4);
    for (ix, id) in running.iter().enumerate() {
        run(cx, Command::GoToConversation(ix as u8 + 1));
        assert!(store.read_with(cx, |store, _| store.is_open(id)));
    }
    for position in [0, 5, 9] {
        assert!(!is_available(cx, Command::GoToConversation(position)));
        run(cx, Command::GoToConversation(position));
        assert!(store.read_with(cx, |store, _| store.is_open(&running[3])));
    }
}

#[gpui::test]
fn the_sidebar_gives_its_room_to_the_conversation(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, harness.conversations[0].id());
    assert!(shows(cx, "Conversations"));
    let left = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.find_by_label("Message").bounds().left()
        })
    };
    let before = left(cx);
    run(cx, Command::ToggleSidebar);
    assert!(!shows(cx, "Conversations"));
    assert!(left(cx) < before);
    cx.update(|window, cx| window.click("open-sidebar", cx));
    assert!(shows(cx, "Conversations"));
    assert_eq!(left(cx), before);
}

#[gpui::test]
fn a_new_conversation_is_asked_for_where_the_user_is(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, harness.conversations[0].id());
    run(cx, Command::NewConversation);
    wait(cx, has_dialog);
    press(cx, "escape");
    wait(cx, |cx| !has_dialog(cx));
    assert!(store.read_with(cx, |store, _| store.is_open(harness.conversations[0].id())));
}

#[gpui::test]
fn what_follows_the_leader_isnt_typed(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, harness.conversations[0].id());
    type_text(cx, "a");

    press_key(cx, "cmd-k", K, false);
    // Held, it waits all the same.
    press_key(cx, "cmd-k", K, true);
    assert_eq!(sign(cx).as_deref(), Some(PENDING));
    press_key(cx, "b", B, false);
    assert_eq!(sign(cx), None);
    assert!(!sidebar_is_open(&store, cx));
    press_key(cx, "b", B, true);
    press_key(cx, "b", B, true);
    assert_eq!(draft_text(&store, cx), "a");
    assert!(!sidebar_is_open(&store, cx));
    // Pressed again, it is a letter.
    press_key(cx, "b", B, false);
    press_key(cx, "b", B, true);
    assert_eq!(draft_text(&store, cx), "abb");

    // One that is no command isn't typed either, and does nothing that it does without the leader.
    press(cx, "cmd-k x");
    assert_eq!(sign(cx).as_deref(), Some("⌘K X: not a command"));
    press(cx, "cmd-k cmd-a c");
    press(cx, "cmd-k backspace");
    assert_eq!(draft_text(&store, cx), "abbc");
    // With it or without.
    press(cx, "cmd-k cmd-b");
    assert!(sidebar_is_open(&store, cx));
    press(cx, "cmd-b");
    assert!(!sidebar_is_open(&store, cx));
    // The composer has kept the focus, and has every other key.
    type_text(cx, "d[k");
    press(cx, "ctrl-a");
    type_text(cx, "e");
    press(cx, "ctrl-k");
    assert_eq!(draft_text(&store, cx), "e");
}

#[gpui::test]
fn escape_gives_up_the_leader_and_does_nothing_else(cx: &mut TestAppContext) {
    let harness = Harness::start(&["abort"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, harness.conversations[0].id());
    type_text(cx, "Go");
    press(cx, "enter");
    run_until(&store, cx, is_running);
    let is_running = |cx: &mut VisualTestContext| store.read_with(cx, |store, _| is_running(store));
    let give_up = |cx: &mut VisualTestContext| {
        press(cx, "cmd-k");
        assert_eq!(sign(cx).as_deref(), Some(PENDING));
        press(cx, "escape");
        assert_eq!(sign(cx), None);
        wait_for_motion(cx);
        assert!(is_running(cx));
    };
    let has =
        |cx: &mut VisualTestContext, id: &'static str| cx.update(|window, _| window.try_find(id).is_some());

    type_text(cx, "/qui");
    wait(cx, |cx| shows(cx, "/quit"));
    give_up(cx);
    assert!(shows(cx, "/quit"));
    press(cx, "escape");
    assert!(!shows(cx, "/quit"));

    cx.update(|window, cx| window.click("model-picker", cx));
    wait(cx, |cx| has(cx, "command"));
    give_up(cx);
    assert!(has(cx, "command"));
    press(cx, "escape");
    wait(cx, |cx| !has(cx, "command"));

    cx.update(|window, cx| window.click("session-menu", cx));
    wait(cx, |cx| has(cx, "popup-menu"));
    give_up(cx);
    assert!(has(cx, "popup-menu"));
    click(cx, "Rename");
    wait(cx, has_dialog);
    give_up(cx);
    assert!(has_dialog(cx));
    press(cx, "escape");
    wait(cx, |cx| !has_dialog(cx));
    wait_for_motion(cx);

    give_up(cx);
    assert_eq!(draft_text(&store, cx), "/qui");
    press(cx, "escape");
    run_until(&store, cx, |store| !super::is_running(store));
}

#[gpui::test]
fn shortcuts_are_off_over_a_popover_a_menu_and_a_dialog(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    let id = harness.conversations[0].id();
    select(&store, cx, id);
    let has =
        |cx: &mut VisualTestContext, id: &'static str| cx.update(|window, _| window.try_find(id).is_some());
    let try_all = |cx: &mut VisualTestContext| {
        for (keys, key) in [("cmd-k b", "B"), ("cmd-k 2", "2"), ("cmd-k cmd-]", "]"), ("cmd-k p", "P")] {
            press(cx, keys);
            assert_eq!(sign(cx), Some(format!("⌘K {key} is off while a dialog is open")));
        }
        press(cx, "cmd-b cmd-2 cmd-p");
        assert!(sidebar_is_open(&store, cx) && store.read_with(cx, |store, _| store.is_open(id)));
        // The help is over it, and goes with the key it came with.
        press(cx, "cmd-k h");
        assert!(has_help(cx));
        press(cx, "cmd-k h");
        assert!(!has_help(cx));
    };

    cx.update(|window, cx| window.click("model-picker", cx));
    wait(cx, |cx| has(cx, "command"));
    try_all(cx);
    press(cx, "escape");
    wait(cx, |cx| !has(cx, "command"));

    cx.update(|window, cx| window.click("session-menu", cx));
    wait(cx, |cx| has(cx, "popup-menu"));
    try_all(cx);
    assert!(has(cx, "popup-menu"));
    click(cx, "Rename");
    wait(cx, has_dialog);
    wait_for_motion(cx);
    try_all(cx);
    // What is typed goes on in the dialog.
    assert!(has_dialog(cx) && shows(cx, "Session name"));
    press(cx, "cmd-a");
    type_text(cx, "Named");
    let typed = cx.update(|window, cx| window.focused_input(cx).unwrap().value(cx));
    assert_eq!(&*typed, "Named");
    press(cx, "escape");
    wait(cx, |cx| !has_dialog(cx));
    wait_for_motion(cx);
    press(cx, "cmd-b");
    assert!(!sidebar_is_open(&store, cx));
}

#[gpui::test]
fn a_question_leaves_the_shortcuts_on_and_isnt_answered_by_them(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/dialogs.jsonl", "chat"]);
    let proxy = Proxy::new(&harness);
    let conversation = &harness.conversations[0];
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    select(&store, cx, conversation.id());
    send_prompt(&store, cx, conversation.id());
    dialog(cx, "Which environment?");
    // Alone, 9 and 2 would be answers, or go to a conversation.
    press(cx, "cmd-k 9");
    press(cx, "cmd-k b");
    assert!(!sidebar_is_open(&store, cx));
    press(cx, "cmd-k escape");
    wait_for_motion(cx);
    dialog(cx, "Which environment?");
    assert!(proxy.answers().is_empty());
    press(cx, "cmd-k h");
    assert!(has_help(cx));
    press(cx, "escape");
    assert!(!has_help(cx));
    // It has the focus again.
    dialog(cx, "Which environment?");
    press(cx, "2");
    wait(cx, |_| !proxy.answers().is_empty());
}

#[gpui::test]
fn shortcuts_need_no_focus(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    cx.update(|window, cx| assert!(window.focused(cx).is_none()));
    press(cx, "cmd-k h");
    assert!(has_help(cx));
    press(cx, "escape");
    assert!(!has_help(cx));
    press(cx, "cmd-k b");
    assert!(!sidebar_is_open(&store, cx));
    press(cx, "cmd-1");
    run_until(&store, cx, |store| store.session().is_some());
    wait_for_motion(cx);
    type_text(cx, "a");
    assert_eq!(draft_text(&store, cx), "a");
}

#[gpui::test]
fn the_focus_isnt_lost_with_the_sidebar(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, harness.conversations[0].id());
    // Its first control has the focus.
    let control = cx.update(|window, cx| {
        window.blur(cx);
        window.focus_next(cx);
        window.focused(cx).unwrap()
    });
    press(cx, "cmd-b");
    wait_for_motion(cx);
    cx.update(|window, _| assert!(!control.is_focused(window) && !control.is_rendered(window)));
    press(cx, "cmd-k ]");
    run_until(&store, cx, |store| store.is_open(harness.conversations[1].id()) && store.session().is_some());
    type_text(cx, "a");
    assert_eq!(draft_text(&store, cx), "a");
}

#[gpui::test]
fn a_window_that_isnt_active_any_more_gives_up_the_leader(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    cx.update(|window, _| window.activate_window());
    select(&store, cx, harness.conversations[0].id());
    press(cx, "cmd-k");
    assert_eq!(sign(cx).as_deref(), Some(PENDING));
    cx.deactivate_window();
    assert_eq!(sign(cx), None);
    cx.update(|window, _| window.activate_window());
    type_text(cx, "b");
    assert_eq!(draft_text(&store, cx), "b");
    assert!(sidebar_is_open(&store, cx));
}

#[gpui::test]
fn another_window_has_its_keys(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let mut other = cx.add_empty_window().clone();
    let (store, cx) = open_listed(harness.api.clone(), cx);
    for keys in ["cmd-b", "cmd-k", "b"] {
        other.update(|window, cx| window.dispatch_keystroke(Keystroke::parse(keys).unwrap(), cx));
    }
    assert_eq!(sign(cx), None);
    assert!(sidebar_is_open(&store, cx));
}

/// Has an input method compose `text` in the composer, or end.
pub fn compose(cx: &mut VisualTestContext, text: Option<&str>) {
    cx.update(|window, cx| {
        let Some(AnyInputState::Textarea(input)) = window.focused_input(cx) else { panic!() };
        input.update(cx, |input, cx| match text {
            Some(text) => input.replace_and_mark_text_in_range(None, text, None, window, cx),
            None => input.unmark_text(window, cx),
        });
    });
    cx.run_until_parked();
}

#[gpui::test]
fn an_input_method_keeps_its_keys_and_gets_none_after_the_leader(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, harness.conversations[0].id());
    compose(cx, Some("に"));
    press(cx, "cmd-k cmd-b");
    assert_eq!(sign(cx), None);
    assert!(sidebar_is_open(&store, cx));
    // One that begins while the leader waits ends it.
    compose(cx, None);
    press(cx, "cmd-k");
    compose(cx, Some("ほ"));
    press(cx, "enter");
    assert_eq!(sign(cx), None);
    compose(cx, None);
    let before = draft_text(&store, cx);

    // What macOS gives the text field without asking the window, as it does for an input method. A modifier
    // is the only key that the leader lets through.
    let insert = |cx: &mut VisualTestContext| {
        let text = Keystroke { key: "shift".into(), key_char: Some("ん".into()), ..Default::default() };
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.dispatch_keystroke(text, cx)
        });
        cx.run_until_parked();
    };
    press(cx, "cmd-k");
    insert(cx);
    assert_eq!(draft_text(&store, cx), before);
    press(cx, "escape");
    insert(cx);
    assert_eq!(draft_text(&store, cx), format!("{before}ん"));
}

/// How often the window is drawn for a key and for a time without any.
fn draws(cx: &mut VisualTestContext, key: Option<&'static str>, time: Duration) -> usize {
    let before = Keyboard::renders();
    if let Some(key) = key {
        cx.update(|window, cx| window.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx));
        cx.run_until_parked();
    }
    cx.executor().advance_clock(time);
    cx.run_until_parked();
    Keyboard::renders() - before
}

#[gpui::test]
fn the_pill_is_drawn_once_to_come_and_once_to_go(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let (_, cx) = open_listed(harness.api.clone(), cx);
    press(cx, "a");
    wait_for_motion(cx);
    let moment = Duration::from_millis(100);
    assert_eq!(draws(cx, Some("cmd-k"), Duration::from_secs(20)), 1);
    assert_eq!(draws(cx, Some("x"), Keyboard::NOTICE_TIME - moment), 1);
    assert_eq!(sign(cx).as_deref(), Some("⌘K X: not a command"));
    assert_eq!(draws(cx, None, moment * 2), 1);
    assert_eq!(sign(cx), None);
    assert_eq!(draws(cx, None, Duration::from_secs(20)), 0);
    // The time of a notice isn't that of the next.
    draws(cx, Some("cmd-k"), moment);
    draws(cx, Some("x"), Keyboard::NOTICE_TIME - moment);
    draws(cx, Some("cmd-k"), Duration::from_secs(20));
    assert_eq!(sign(cx).as_deref(), Some(PENDING));
    assert_eq!(draws(cx, Some("escape"), Duration::from_secs(20)), 1);
}

#[gpui::test]
fn clicks_go_through_the_pill_and_it_is_over_a_dialog(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, harness.conversations[0].id());
    press(cx, "cmd-k h");
    assert!(has_help(cx));
    press(cx, "cmd-k");
    assert_eq!(sign(cx).as_deref(), Some(PENDING));
    // What is there is what closes the dialog.
    let position = cx.update(|window, cx| {
        window.render_frame(cx);
        window.find("shortcut-sign").bounds().center()
    });
    cx.simulate_click(position, Default::default());
    assert!(!has_help(cx));
}

#[gpui::test]
fn the_help_has_every_command_with_its_keys(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let (_, cx) = open_listed(harness.api.clone(), cx);
    press(cx, "cmd-k h");
    assert!(has_help(cx));
    let listed: Vec<String> = cx.update(|window, _| {
        let items = window.within("surface").find_all_by_role(Role::ListItem);
        items.iter().filter_map(|item| Some(item.label()?.to_owned())).collect()
    });
    let expected = [
        "Search or jump: ⌘K P, ⌘P",
        "New conversation: ⌘K C",
        "Previous conversation: ⌘K [",
        "Next conversation: ⌘K ]",
        "Go to conversation 1–9: ⌘K 1–9, ⌘1–9",
        "Toggle sidebar: ⌘K B, ⌘B",
        "Toggle review: ⌘K R, ⌘R",
        "Settings: ⌘K S, ⌘,",
        "Keyboard shortcuts: ⌘K H",
    ];
    assert_eq!(listed, expected);
}
