//! Picking lines by their numbers.

use gpui_kit::base::TextSelection;
use gpui_kit::component::WindowExt as _;
use gpui_kit::{Modifiers, MouseButton};

use super::*;
use crate::views::lines::LineSelection;
use crate::views::renders::REVIEW;

const WORDS: &str = "data/words.ts";

/// Presses at one place and moves to the other, without releasing.
fn press_and_move(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    draw(cx);
}

#[gpui::test]
fn picked_lines_become_a_reference(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let head = harness.conversations[0].git(&["rev-parse", "--short", "HEAD"]);
    let (store, cx) = open_review(&harness, Tab::Changes, cx);
    let picked = |cx: &mut VisualTestContext, path: &str, side, from, to| {
        pick(cx, path, side, from, to);
        let text = draft_text(&store, cx);
        store.update(cx, |store, cx| {
            let agent = store.conversation.as_ref().unwrap().agent_id.clone();
            store.drafts.update(cx, |drafts, cx| drafts.replace(&agent, String::new(), cx));
        });
        text
    };
    go_to(cx, "Modified data/words.ts");
    assert_eq!(picked(cx, WORDS, Side::New, 8, 8), "@data/words.ts:8 ");
    assert_eq!(testing::picked(WORDS), Some(LineSelection { side: Side::New, start: 8, end: 8 }));
    // Backwards, and over a line that isn't on the side of the one pressed.
    assert_eq!(picked(cx, WORDS, Side::New, 12, 9), "@data/words.ts:9-12 ");
    // A removed line is only in the commit.
    let removed = format!("@{head}:./data/words.ts:10 ");
    assert_eq!(picked(cx, WORDS, Side::Old, 10, 10), removed);
    assert_eq!(testing::picked(WORDS), Some(LineSelection { side: Side::Old, start: 10, end: 10 }));

    // Of a file that was renamed, by the name it had there.
    go_to(cx, "Renamed src/old-name.ts → src/new-name.ts");
    let removed = format!("@{head}:./src/old-name.ts:15 ");
    assert_eq!(picked(cx, "src/new-name.ts", Side::Old, 15, 15), removed);
    go_to(cx, "Modified docs/release notes.md");
    let quoted = "@\"docs/release notes.md\":1-3 ";
    assert_eq!(picked(cx, "release notes.md", Side::New, 1, 3), quoted);
}

#[gpui::test]
fn numbers_pick_lines_and_text_is_selected(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let (store, cx) = open_review(&harness, Tab::Changes, cx);
    go_to(cx, "Modified data/words.ts");
    let selected = |cx: &mut VisualTestContext| cx.update(TextSelection::selected_text);

    let (from, to) = (number(cx, WORDS, Side::New, 7), number(cx, WORDS, Side::New, 9));
    press_and_move(cx, from, to + point(px(200.), px(0.)));
    assert_eq!(selected(cx), "");
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    assert_eq!(draft_text(&store, cx), "@data/words.ts:7-9 ");

    let text = |line| testing::text(WORDS, Side::New, line).unwrap();
    let copied = drag(cx, text(7), text(8));
    assert_eq!(copied, "  \"word 7 of the list\",\n");
    assert_eq!(draft_text(&store, cx), "@data/words.ts:7-9 ");
}

#[gpui::test]
fn a_drag_past_the_edge_scrolls_and_goes_on(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let folder = &harness.conversations[0].cwd;
    let text: String = (1..=2000).map(|line| format!("line {line}\n")).collect();
    std::fs::write(format!("{folder}/long.txt"), text).unwrap();
    let (store, cx) = open_review(&harness, Tab::Changes, cx);
    go_to(cx, "Untracked long.txt");
    let from = number(cx, "long.txt", Side::New, 3);
    let edge = point(from.x, px(795.));
    // A press at the edge doesn't scroll, or no line there could be picked.
    let last = (1..=2000).take_while(|line| testing::number("long.txt", Side::New, *line).is_some()).last();
    let at_edge = number(cx, "long.txt", Side::New, last.unwrap());
    cx.simulate_mouse_down(at_edge, MouseButton::Left, Modifiers::default());
    let pass = |cx: &mut VisualTestContext, times| {
        for _ in 0..times {
            cx.executor().advance_clock(Duration::from_millis(16));
            cx.run_until_parked();
            draw(cx);
        }
    };
    pass(cx, 5);
    assert_eq!(testing::number("long.txt", Side::New, 3), Some(from));
    cx.simulate_mouse_up(at_edge, MouseButton::Left, Modifiers::default());
    assert_eq!(draft_text(&store, cx), format!("@long.txt:{} ", last.unwrap()));

    press_and_move(cx, from, edge);
    pass(cx, 40);
    assert_eq!(testing::number("long.txt", Side::New, 3), None, "out of sight");
    cx.simulate_mouse_up(edge, MouseButton::Left, Modifiers::default());
    let LineSelection { start, end, .. } = testing::picked("long.txt").unwrap();
    assert!(start == 3 && end > last.unwrap() + 10, "{start}-{end}");
    // Nothing goes on after that.
    cx.run_until_parked();
    let rendered = REVIEW.get();
    for _ in 0..5 {
        cx.executor().advance_clock(Duration::from_millis(16));
        cx.run_until_parked();
    }
    assert_eq!(REVIEW.get(), rendered);
    let place = number(cx, "long.txt", Side::New, end);

    // At the end of the file there is nothing more to scroll to: what comes after it stays out.
    let below = edge + point(px(0.), px(40.));
    press_and_move(cx, place, below);
    wait(cx, |_| testing::number("long.txt", Side::New, 2000).is_some());
    pass(cx, 5);
    cx.simulate_mouse_up(below, MouseButton::Left, Modifiers::default());
    assert_eq!(testing::picked("long.txt").unwrap().end, 2000);
}

#[gpui::test]
fn moving_over_a_line_draws_only_when_it_is_another_one(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let (_, cx) = open_review(&harness, Tab::Changes, cx);
    go_to(cx, "Modified data/words.ts");
    let line = |line| testing::text(WORDS, Side::New, line).unwrap();
    let renders = |cx: &mut VisualTestContext, place| {
        let before = REVIEW.get();
        cx.simulate_mouse_move(place, None, Modifiers::default());
        cx.run_until_parked();
        REVIEW.get() - before
    };
    draw(cx);
    let (first, second) = (line(8), line(9));
    renders(cx, first);
    assert_eq!(renders(cx, first + point(px(30.), px(2.))), 0);
    assert_eq!(renders(cx, second), 1);
    assert_eq!(renders(cx, second + point(px(60.), px(0.))), 0);
}

#[gpui::test]
fn a_path_that_cannot_be_written_is_not_referenced(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let folder = &harness.conversations[0].cwd;
    std::fs::write(format!("{folder}/a \"quoted\" name.txt"), "One line\n").unwrap();
    let (store, cx) = open_review(&harness, Tab::Changes, cx);
    go_to(cx, "Untracked a \"quoted\" name.txt");
    pick(cx, "name.txt", Side::New, 1, 1);
    assert_eq!(draft_text(&store, cx), "");
    assert_eq!(cx.update(|window, cx| window.notifications(cx).len()), 1);
}
