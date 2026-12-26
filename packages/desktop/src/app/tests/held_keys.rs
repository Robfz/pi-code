//! Keys held down: what repeats goes to whatever has the focus by then. As on macOS, gpui's event of a repeated
//! Escape doesn't say that it repeats.

use super::dialogs::dialog;
use super::keyboard::{compose, press_key};
use super::navigation::has;
use super::proxy::Proxy;
use super::review::{open_pane, open_review};
use super::sessions::has_dialog;
use super::*;
use crate::review::Tab;

/// The key codes of macOS.
const RETURN: u16 = 36;
const ESCAPE: u16 = 53;

/// Presses the key and holds it for a while.
fn hold(cx: &mut VisualTestContext, keys: &str, code: u16) {
    press_key(cx, keys, code, false);
    for _ in 0..3 {
        press_key(cx, keys, code, true);
        // What closes goes over a moment.
        cx.executor().advance_clock(Duration::from_millis(400));
        cx.run_until_parked();
        cx.update(|window, cx| window.render_frame(cx));
    }
}

#[gpui::test]
fn an_escape_held_down_does_one_thing(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review:abort"]);
    let (store, cx) = open_review(&harness, Tab::Tree, cx);
    send_prompt(&store, cx, harness.conversations[0].id());
    run_until(&store, cx, is_running);
    let still_runs = |cx: &mut VisualTestContext, after: &str| {
        // Stopping it takes a moment too.
        thread::sleep(Duration::from_millis(100));
        cx.run_until_parked();
        assert!(store.read_with(cx, |store, _| is_running(store)), "after {after}");
    };
    let click = |cx: &mut VisualTestContext, label: &str| {
        super::sessions::click(cx, label);
        cx.run_until_parked();
    };

    cx.update(|window, cx| window.click("model-picker", cx));
    wait(cx, |cx| has(cx, "command"));
    hold(cx, "escape", ESCAPE);
    wait(cx, |cx| !has(cx, "command"));
    still_runs(cx, "the model picker");
    // An empty tree takes no focus.
    wait(cx, |cx| shows(cx, "Session tree"));
    click(cx, "Tree");
    hold(cx, "escape", ESCAPE);
    still_runs(cx, "the tree");
    open_pane(&store, cx, Tab::Files);
    click(cx, "Files");
    type_text(cx, "note");
    // The search has a text: that goes, and no more.
    hold(cx, "escape", ESCAPE);
    type_text(cx, "x");
    assert_eq!(draft_text(&store, cx), "");
    press(cx, "backspace");
    hold(cx, "escape", ESCAPE);
    still_runs(cx, "the search");
    press(cx, "cmd-p");
    hold(cx, "escape", ESCAPE);
    assert!(!has_dialog(cx));
    still_runs(cx, "the palette");
    type_text(cx, "/qui");
    wait(cx, |cx| shows(cx, "/quit"));
    hold(cx, "escape", ESCAPE);
    assert!(!shows(cx, "/quit"));
    still_runs(cx, "the completions");
    press_key(cx, "escape", ESCAPE, false);
    run_until(&store, cx, |store| !is_running(store));
}

#[gpui::test]
fn an_escape_held_down_does_not_cancel_the_question_below(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/dialogs.jsonl"]);
    let proxy = Proxy::new(&harness);
    let id = harness.conversations[0].id();
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    select(&store, cx, id);
    send_prompt(&store, cx, id);
    dialog(cx, "Which environment?");
    press(cx, "cmd-p");
    hold(cx, "escape", ESCAPE);
    assert!(!has_dialog(cx));
    dialog(cx, "Which environment?");
    assert!(proxy.answers().is_empty());
    // One is cancelled, and not the one that comes after it.
    hold(cx, "escape", ESCAPE);
    dialog(cx, "Run the migrations?");
    hold_on(cx, "enter", RETURN);
    dialog(cx, "Run the migrations?");
    assert_eq!(proxy.answers().len(), 1);
}

#[gpui::test]
fn an_enter_held_down_sends_nothing_more(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let proxy = Proxy::new(&harness);
    let [first, second] = [0, 1].map(|ix| harness.conversations[ix].id());
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    select(&store, cx, second);
    type_text(cx, "not yet");
    select(&store, cx, first);
    press(cx, "cmd-p");
    type_text(cx, "question 2");
    hold(cx, "enter", RETURN);
    run_until(&store, cx, |store| store.is_open(second) && store.session().is_some());
    hold_on(cx, "enter", RETURN);
    assert_eq!(draft_text(&store, cx), "not yet");

    // A command that is picked isn't sent with it.
    press(cx, "cmd-a");
    type_text(cx, "/comp");
    wait(cx, |cx| shows(cx, "/compact"));
    hold(cx, "enter", RETURN);
    assert_eq!(draft_text(&store, cx), "/compact ");
    assert!(proxy.commands().is_empty());

    press(cx, "cmd-a");
    type_text(cx, "Go");
    hold(cx, "enter", RETURN);
    type_text(cx, "on");
    hold_on(cx, "enter", RETURN);
    hold_on(cx, "alt-enter", RETURN);
    assert_eq!(draft_text(&store, cx), "on");
    wait(cx, |_| proxy.commands().len() == 1);
    assert_eq!(proxy.commands()[0]["message"], "Go");
}

/// Has the key repeat that was pressed before.
fn hold_on(cx: &mut VisualTestContext, keys: &str, code: u16) {
    for _ in 0..3 {
        press_key(cx, keys, code, true);
    }
}

#[gpui::test]
fn what_is_typed_repeats(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, harness.conversations[0].id());
    let mut go = |keys, code, expected: &str| {
        press_key(cx, keys, code, false);
        hold_on(cx, keys, code);
        assert_eq!(draft_text(&store, cx), expected, "{keys}");
    };
    go("a", 0, "aaaa");
    go("shift-enter", RETURN, "aaaa\n\n\n\n");
    go("b", 11, "aaaa\n\n\n\nbbbb");
    go("left", 123, "aaaa\n\n\n\nbbbb");
    go("backspace", 51, "aaaabbbb");
}

#[gpui::test]
fn an_input_method_keeps_its_keys_that_repeat(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, harness.conversations[0].id());
    let got = Rc::new(Cell::new(0));
    let _keys = cx.update(|_, cx| {
        let got = got.clone();
        cx.observe_keystrokes(move |_, _, _| got.set(got.get() + 1))
    });
    // It ends what is composed, and there the method's keys end.
    compose(cx, Some("に"));
    hold_on(cx, "escape", ESCAPE);
    assert_eq!(got.get(), 1);
    compose(cx, Some("ほ"));
    press_key(cx, "enter", RETURN, true);
    assert_eq!(got.get(), 2);
}
