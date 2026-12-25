//! The bodies of pi's own tools, and the cards of its changes.

use gpui_kit::base::TextSelection;
use gpui_kit::{
    ListOffset, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput,
    Point, ScrollDelta, ScrollEvent, TouchPhase, point, px,
};
use serde_json::{Value, json};

use super::recording::Recording;
use super::transcript::{draw, jump};
use super::*;
use crate::views::renders::LINES;

/// The rows of a session with one turn: its message, "Worked", a row per call, the answer.
const FIRST_CALL: usize = 2;

struct Call {
    name: &'static str,
    args: Value,
    text: String,
    details: Value,
    is_error: bool,
}

fn call(name: &'static str, args: Value, text: impl Into<String>) -> Call {
    Call { name, args, text: text.into(), details: json!({}), is_error: false }
}

fn edit(patch: String) -> Call {
    let args = json!({ "path": "src/a.ts", "edits": [{}] });
    Call { details: json!({ "patch": patch }), ..call("edit", args, "ok") }
}

/// Opens a session of `calls`, with room to scroll below, and the turn's work unfolded.
fn open_calls(calls: Vec<Call>, cx: &mut TestAppContext) -> (Harness, Entity<Store>, &mut VisualTestContext) {
    let mut messages = vec![json!({ "role": "user", "content": "Go" })];
    for (ix, call) in calls.into_iter().enumerate() {
        let id = format!("c{ix}");
        let asked = json!({ "type": "toolCall", "id": id, "name": call.name, "arguments": call.args });
        messages.push(json!({ "role": "assistant", "content": [asked], "stopReason": "toolUse" }));
        messages.push(json!({ "role": "toolResult", "toolCallId": id, "toolName": call.name,
            "content": [{ "type": "text", "text": call.text }], "details": call.details,
            "isError": call.is_error }));
    }
    let text = "Something to scroll through.\n\n".repeat(50);
    messages.push(
        json!({ "role": "assistant", "content": [{ "type": "text", "text": text }], "stopReason": "stop" }),
    );
    let recording = Recording::messages(&messages);
    let harness = Harness::start(&[recording.path()]);
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, harness.conversations[0].id());
    toggle(&store, cx, 1);
    jump(&store, cx, 1);
    (harness, store, cx)
}

/// Opens the row at `ix`, or closes it.
fn toggle(store: &Entity<Store>, cx: &mut VisualTestContext, ix: usize) {
    store.update(cx, |store, cx| {
        let row = store.conversation.as_ref().unwrap().row(ix).unwrap().clone();
        store.set_open(&row.key, row.key.clone(), row.open != Some(true), cx);
    });
    draw(cx);
}

fn bounds(store: &Entity<Store>, cx: &mut VisualTestContext, ix: usize) -> gpui_kit::Bounds<Pixels> {
    store.read_with(cx, |store, _| {
        store.conversation.as_ref().unwrap().list.bounds_for_item(ix).expect("the row is in sight")
    })
}

/// The left edge of the column, and `y` below the top of the row.
fn at(store: &Entity<Store>, cx: &mut VisualTestContext, ix: usize, x: f32, y: f32) -> Point<Pixels> {
    let row = bounds(store, cx, ix);
    point(row.center().x - px(688. / 2.) + px(x), row.top() + px(y))
}

fn drag(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) -> String {
    cx.update(|window, cx| {
        window.drag(from, to, cx);
        window.render_frame(cx);
        TextSelection::selected_text(window, cx)
    })
}

/// The text of the row, below its line, from corner to corner.
fn text_of(store: &Entity<Store>, cx: &mut VisualTestContext, ix: usize) -> String {
    let height = bounds(store, cx, ix).size.height;
    let from = at(store, cx, ix, 17., 50.);
    let to = at(store, cx, ix, 680., f32::from(height) - 24.);
    drag(cx, from, to)
}

fn patch(changes: usize) -> String {
    let lines: String = (0..changes).map(|ix| format!("-old {ix}\n+new {ix}\n")).collect();
    format!("--- a\n+++ a\n@@ -1,{changes} +1,{changes} @@\n{lines}")
}

#[gpui::test]
fn a_long_change_shows_its_first_lines_until_it_is_opened(cx: &mut TestAppContext) {
    let empty = edit("Binary files differ\n".to_owned());
    let (_harness, store, cx) = open_calls(vec![edit(patch(6)), edit(patch(750)), empty], cx);
    let height = |cx: &mut VisualTestContext, ix| f32::from(bounds(&store, cx, ix).size.height);
    // The space above, the header, the lines, the space below: 12 lines show whole.
    let short = height(cx, FIRST_CALL);
    assert_eq!(short, 4. + 36. + 12. * 20. + 12.);
    let preview = height(cx, FIRST_CALL + 1);
    assert_eq!(preview, 4. + 36. + 8. * 20. + 36.);

    assert_eq!(height(cx, FIRST_CALL + 2), 4. + 36. + 12.);

    assert!(shows(cx, "Show full diff"));
    LINES.set(0);
    cx.update(|window, cx| {
        window.click("c1:full", cx);
        window.render_frame(cx);
    });
    assert_eq!(height(cx, FIRST_CALL + 1), 4. + 36. + 1500. * 20. + 36.);
    // Only the lines in sight are drawn, however many there are.
    assert!(LINES.get() < 200, "{}", LINES.get());
    // Its colours don't change its height.
    cx.run_until_parked();
    draw(cx);
    assert_eq!(height(cx, FIRST_CALL + 1), 4. + 36. + 1500. * 20. + 36.);
}

#[gpui::test]
fn a_change_is_copied_without_its_numbers_and_signs(cx: &mut TestAppContext) {
    let change = "@@ -4,3 +4,3 @@ fn\n one\n-\ttwo\n+\ttwo, and three\n four\n".to_owned();
    let written = call("write", json!({ "path": "b.txt", "content": "alpha beta\ngamma\n" }), "ok");
    let (_harness, store, cx) = open_calls(vec![edit(change), written], cx);
    let from = at(&store, cx, FIRST_CALL, 4., 74.);
    let to = at(&store, cx, FIRST_CALL, 680., 74. + 3. * 20.);
    assert_eq!(drag(cx, from, to), "one\n\ttwo\n\ttwo, and three\nfour");
    // Over two cards.
    let to = at(&store, cx, FIRST_CALL + 1, 680., 50.);
    assert_eq!(drag(cx, from, to), "one\n\ttwo\n\ttwo, and three\nfour\nalpha beta");
    press(cx, "cmd-c");
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("one\n\ttwo\n\ttwo, and three\nfour\nalpha beta"));
    // Upwards.
    let from = at(&store, cx, FIRST_CALL + 1, 680., 70.);
    let to = at(&store, cx, FIRST_CALL + 1, 4., 50.);
    assert_eq!(drag(cx, from, to), "alpha beta\ngamma");

    // Words, the second after a tab.
    for (word, expected) in
        [(at(&store, cx, FIRST_CALL + 1, 50., 50.), "alpha"), (at(&store, cx, FIRST_CALL, 112., 98.), "two")]
    {
        for click_count in [1, 2] {
            mouse(cx, word, MouseEvent::Down { click_count });
            mouse(cx, word, MouseEvent::Up);
        }
        assert_eq!(cx.update(TextSelection::selected_text), expected);
    }
}

enum MouseEvent {
    Down { click_count: usize },
    Move,
    Up,
}

/// The left button at a point.
fn mouse(cx: &mut VisualTestContext, position: Point<Pixels>, event: MouseEvent) {
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    let event = match event {
        MouseEvent::Down { click_count } => PlatformInput::MouseDown(MouseDownEvent {
            position,
            button,
            modifiers,
            click_count,
            first_mouse: false,
        }),
        MouseEvent::Move => {
            PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: Some(button), modifiers })
        }
        MouseEvent::Up => {
            PlatformInput::MouseUp(MouseUpEvent { position, button, modifiers, click_count: 1 })
        }
    };
    cx.update(|window, cx| {
        window.dispatch_event(event, cx);
        window.render_frame(cx);
    });
}

/// A turn of the wheel over a point.
fn wheel(cx: &mut VisualTestContext, position: Point<Pixels>, y: f32, touch_phase: TouchPhase) {
    cx.update(|window, cx| {
        let delta = ScrollDelta::Pixels(point(px(0.), px(y)));
        let event = ScrollEvent { position, delta, touch_phase, ..Default::default() };
        window.dispatch_event(PlatformInput::Scroll(event), cx);
        window.render_frame(cx);
    });
}

fn top(store: &Entity<Store>, cx: &mut VisualTestContext) -> (usize, f32) {
    let top: ListOffset =
        store.read_with(cx, |store, _| store.conversation.as_ref().unwrap().list.logical_scroll_top());
    (top.item_ix, top.offset_in_item.into())
}

#[gpui::test]
fn a_long_output_scrolls_on_its_own(cx: &mut TestAppContext) {
    let output = (1..=5000).map(|ix| format!("line {ix}")).collect::<Vec<_>>().join("\n");
    let (_harness, store, cx) = open_calls(vec![call("bash", json!({ "command": "seq" }), output)], cx);
    LINES.set(0);
    toggle(&store, cx, FIRST_CALL);
    // Its line, the padding, the command, the output, how it ended, and the space below.
    assert_eq!(
        f32::from(bounds(&store, cx, FIRST_CALL).size.height),
        36. + 24. + 20. + 6. + 320. + 6. + 20. + 8.
    );
    assert!(LINES.get() < 100, "{}", LINES.get());

    let over = at(&store, cx, FIRST_CALL, 300., 200.);
    let below = over + point(px(0.), px(280.));
    let first_line = |cx: &mut VisualTestContext| {
        let from = at(&store, cx, FIRST_CALL, 16., 86.);
        drag(cx, from, from + point(px(600.), px(2.)))
    };
    let start = top(&store, cx);
    assert_eq!(first_line(cx), "line 1");
    wheel(cx, over, -200., TouchPhase::Started);
    wheel(cx, over, -200., TouchPhase::Moved);
    assert_eq!((first_line(cx).as_str(), top(&store, cx)), ("line 21", start));
    // At its end, the same gesture doesn't go on in the transcript.
    wheel(cx, over, -200_000., TouchPhase::Moved);
    wheel(cx, over, -100., TouchPhase::Moved);
    assert_eq!((first_line(cx).as_str(), top(&store, cx)), ("line 4985", start));
    // Another does.
    wheel(cx, over, -10., TouchPhase::Started);
    let moved = top(&store, cx);
    assert!(moved > start, "{moved:?}");
    // One that began in the transcript goes on there.
    wheel(cx, below, 5., TouchPhase::Started);
    wheel(cx, over, 5., TouchPhase::Moved);
    assert_eq!((first_line(cx).as_str(), top(&store, cx)), ("line 4985", start));
    // So does one after a pause, for a wheel without phases.
    cx.executor().advance_clock(Duration::from_secs(1));
    wheel(cx, over, 20., TouchPhase::Moved);
    assert_eq!((first_line(cx).as_str(), top(&store, cx)), ("line 4984", start));
}

#[gpui::test]
fn a_selection_reaches_past_what_is_in_sight(cx: &mut TestAppContext) {
    let lines: Vec<String> = (1..=5000).map(|ix| format!("line {ix}")).collect();
    let (_harness, store, cx) =
        open_calls(vec![call("bash", json!({ "command": "seq" }), lines.join("\n"))], cx);
    toggle(&store, cx, FIRST_CALL);
    // Before "line 3".
    let from = at(&store, cx, FIRST_CALL, 16., 130.);
    let to = from + point(px(600.), px(100.));
    mouse(cx, from, MouseEvent::Down { click_count: 1 });
    mouse(cx, to, MouseEvent::Move);
    wheel(cx, to, -20_000., TouchPhase::Started);
    mouse(cx, to, MouseEvent::Move);
    mouse(cx, to, MouseEvent::Up);
    let selected = cx.update(TextSelection::selected_text);
    assert_eq!(selected, lines[2..1008].join("\n"));
}

#[gpui::test]
fn a_command_is_one_surface(cx: &mut TestAppContext) {
    let failed = Call {
        is_error: true,
        ..call(
            "bash",
            json!({ "command": "cd /x && make\nmake test" }),
            "\u{1b}[31mboom\u{1b}[0m\n\nCommand exited with code 2",
        )
    };
    let (_harness, store, cx) = open_calls(vec![failed], cx);
    assert!(shows(cx, "Command failed make exit 2 · boom"));
    toggle(&store, cx, FIRST_CALL);
    // The command whole, the output without what pi says after it.
    assert_eq!(text_of(&store, cx, FIRST_CALL), "cd /x && make\nmake test\nboom");
}

#[gpui::test]
fn a_long_line_wraps_and_is_copied_as_one(cx: &mut TestAppContext) {
    let words = "\tsome words of a long line, é".repeat(20);
    let (_harness, store, cx) = open_calls(vec![edit(format!("@@ -1 +1,2 @@\n one\n+{words}\n"))], cx);
    let height = f32::from(bounds(&store, cx, FIRST_CALL).size.height);
    let rows = (height - 4. - 36. - 12.) / 20.;
    assert!(rows.fract() == 0. && rows > 6., "{rows}");
    let (from, to) = (at(&store, cx, FIRST_CALL, 4., 46.), at(&store, cx, FIRST_CALL, 680., height - 16.));
    assert_eq!(drag(cx, from, to), format!("one\n{words}"));
}

#[gpui::test]
fn a_body_says_what_was_found_or_why_not(cx: &mut TestAppContext) {
    let found = call("grep", json!({ "pattern": "a" }), "x:1: a\nx:2: a\n\n[2 matches limit reached]");
    let args = json!({ "path": "a.ts", "edits": [{}] });
    let failed = Call { is_error: true, ..call("edit", args, "Could not find the text.\nIt must match.") };
    let between = call("bash", json!({ "command": "true" }), "");
    let (_harness, store, cx) = open_calls(vec![found, between, failed], cx);
    assert!(shows(cx, "Searched /a/ · 2 matches") && shows(cx, "Edit failed a.ts Could not find the text."));
    toggle(&store, cx, FIRST_CALL + 2);
    let from = at(&store, cx, FIRST_CALL + 2, 17., 50.);
    let to = at(&store, cx, FIRST_CALL + 2, 680., 80.);
    assert_eq!(drag(cx, from, to), "Could not find the text.\nIt must match.");
    toggle(&store, cx, FIRST_CALL);
    let from = at(&store, cx, FIRST_CALL, 17., 50.);
    assert_eq!(drag(cx, from, from + point(px(600.), px(20.))), "x:1: a\nx:2: a");
}

#[gpui::test]
fn a_file_read_is_copied_as_it_is(cx: &mut TestAppContext) {
    let code = "fn a() {\n\tb();\n}\n";
    let text = format!("{code}\n\n[3 more lines in file. Use offset=13 to continue.]");
    let read = call("read", json!({ "path": "/x/a.rs", "offset": 10, "limit": 3 }), text);
    let missing = Call { is_error: true, ..call("bash", json!({ "command": "x" }), "Command aborted") };
    let (_harness, store, cx) = open_calls(vec![read, missing], cx);
    assert!(shows(cx, "Read a.rs :10-12") && shows(cx, "Command failed x Command aborted"));
    toggle(&store, cx, FIRST_CALL);
    let from = at(&store, cx, FIRST_CALL, 4., 58.);
    assert_eq!(drag(cx, from, from + point(px(600.), px(40.))), "fn a() {\n\tb();\n}");
    cx.update(|window, cx| window.click("c0:copy", cx));
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("fn a() {\n\tb();\n}"));
}

#[gpui::test]
fn the_end_of_a_running_commands_output_is_in_sight(cx: &mut TestAppContext) {
    let output: String = (1..=100).map(|ix| format!("line {ix}\n")).collect();
    let recording = Recording::running("bash", json!({ "command": "seq 100" }), &output);
    let harness = Harness::start(&[recording.path()]);
    let id = harness.conversations[0].id();
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, id);
    send_prompt(&store, cx, id);
    run_until(&store, cx, |store| {
        let tools = store.session().map(|session| &session.live.tools);
        tools.is_some_and(|tools| tools.values().any(|run| run.partial_result.is_some()))
    });
    draw(cx);
    assert!(shows(cx, "Running seq 100"));
    // 24px below the message.
    let (from, to) = (at(&store, cx, 1, 17., 74.), at(&store, cx, 1, 680., 410.));
    let shown = drag(cx, from, to);
    assert!(shown.starts_with("seq 100\nline 1\n") && shown.ends_with("line 100"), "{shown}");
    // From the first line in sight: the last is at the bottom.
    let from = at(&store, cx, 1, 17., 110. + 15. * 20.);
    assert_eq!(drag(cx, from, from + point(px(600.), px(2.))), "line 100");
}
