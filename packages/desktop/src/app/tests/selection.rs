//! Selecting and copying the texts of the transcript.

use gpui_kit::base::TextSelection;
use gpui_kit::{ListOffset, Pixels, Point, point, px};

use super::recording::Recording;
use super::*;

/// Opens a conversation of `messages`, scrolled to the first.
fn open_messages<'a>(
    messages: &[(&str, &str)],
    cx: &'a mut TestAppContext,
) -> (Harness, Entity<Store>, &'a mut VisualTestContext) {
    let filler = ("assistant", "Something to scroll through.\n\n".repeat(50));
    let messages = messages.iter().map(|(role, text)| (*role, (*text).to_owned())).chain([filler]);
    let recording = Recording::session(&messages.collect::<Vec<_>>());
    let harness = Harness::start(&[recording.path()]);
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, harness.conversations[0].id());
    wait(cx, |cx| {
        store.read_with(cx, |store, _| {
            let list = &store.conversation.as_ref().unwrap().list;
            list.scroll_to(ListOffset::default());
            list.bounds_for_item(0).is_some()
        })
    });
    (harness, store, cx)
}

/// The start of the first line in the row at `ix`, and the end of the last.
fn ends(store: &Entity<Store>, cx: &mut VisualTestContext, ix: usize) -> [Point<Pixels>; 2] {
    let row = store.read_with(cx, |store, _| {
        store.conversation.as_ref().unwrap().list.bounds_for_item(ix).expect("the row is in sight")
    });
    let half = px(688. / 2.);
    [point(row.center().x - half, row.top() + px(24.)), point(row.center().x + half, row.bottom() - px(24.))]
}

fn drag(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) -> String {
    cx.update(|window, cx| {
        window.drag(from, to, cx);
        window.render_frame(cx);
        TextSelection::selected_text(window, cx)
    })
}

const MESSAGE: &str = "First *line*\n\n  # indented, `not code`\n- last";

#[gpui::test]
fn a_selection_spans_rows_of_every_kind(cx: &mut TestAppContext) {
    let messages = [
        ("user", MESSAGE),
        ("assistant", "An **answer**"),
        ("error", "It broke\nbadly"),
        ("custom", "a remark"),
        ("user", "Thanks"),
    ];
    let (_harness, store, cx) = open_messages(&messages, cx);
    let [start, _] = ends(&store, cx, 0);
    // After the footer of the first turn.
    let [_, end] = ends(&store, cx, 5);
    // The kit ends a paragraph of an answer with a line of its own.
    let expected = format!("{MESSAGE}\nAn answer\n\nIt broke\nbadly\na remark\n\nThanks");
    assert_eq!(drag(cx, start, end), expected);
}

#[gpui::test]
fn a_message_is_copied_as_it_was_written(cx: &mut TestAppContext) {
    let (_harness, store, cx) = open_messages(&[("user", MESSAGE), ("assistant", "An answer")], cx);
    let [start, end] = ends(&store, cx, 0);
    assert_eq!(drag(cx, start, end), MESSAGE);
    // The composer, which has the focus, has nothing selected.
    press(cx, "cmd-c");
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some(MESSAGE));
    type_text(cx, "typed");
    assert_eq!(draft_text(&store, cx), "typed");
}

#[gpui::test]
fn thinking_is_selected_without_toggling_it(cx: &mut TestAppContext) {
    let (_harness, store, cx) = open_messages(&[("user", "Go"), ("thinking", "Hmm.\nWell.")], cx);
    let is_expanded = |cx: &mut VisualTestContext| {
        store
            .read_with(cx, |store, _| store.conversation.as_ref().unwrap().row(2).unwrap().open == Some(true))
    };
    // In the work of the turn, which is folded.
    store.update(cx, |store, cx| {
        let key = store.conversation.as_ref().unwrap().row(1).unwrap().key.clone();
        store.set_open(&key, key.clone(), true, cx);
    });
    cx.update(|window, cx| window.render_frame(cx));
    let [toggle, _] = ends(&store, cx, 2);
    let toggle = toggle + point(px(30.), px(-6.));
    cx.simulate_click(toggle, Default::default());
    assert!(is_expanded(cx));
    cx.update(|window, cx| window.render_frame(cx));
    let [start, end] = ends(&store, cx, 2);
    assert_eq!(drag(cx, start + point(px(0.), px(16.)), end + point(px(0.), px(8.))), "Hmm.\nWell.");
    assert!(is_expanded(cx));
    cx.simulate_click(toggle, Default::default());
    assert!(!is_expanded(cx));
}
