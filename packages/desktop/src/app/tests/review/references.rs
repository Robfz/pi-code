//! What leads from the transcript and the composer to the pane, and from the transcript's changes to the
//! composer.

use std::path::Path;

use gpui_kit::base::TextSelection;
use gpui_kit::{Modifiers, MouseButton};
use serde_json::{Value, json};

use super::*;
use crate::app::tests::recording::Recording;
use crate::app::tests::transcript::jump;
use crate::app::tests::turns::{answer, call, text, user};
use crate::review::{OpenFile, ReviewState};
use crate::views::lines::LineSelection;
use crate::views::renders::{REVIEW, TRANSCRIPT};

/// Opens a conversation of these messages in the folder of `review`, scrolled to its start.
pub fn open<'a>(
    messages: &[Value],
    cx: &'a mut TestAppContext,
) -> (Harness, Entity<Store>, &'a mut VisualTestContext) {
    let recording = Recording::messages(messages);
    let harness = Harness::start(&[&format!("review:{}", recording.path())]);
    let id = harness.conversations[0].id();
    harness.wait_for(id, |s| s.git_status.status().is_some());
    let (store, cx) = open_window(&harness, cx);
    cx.simulate_resize(size(px(1400.), px(900.)));
    select(&store, cx, id);
    jump(&store, cx, 0);
    (harness, store, cx)
}

pub fn said(words: &str) -> Value {
    answer(2000, json!([text(words)]))
}

fn review(store: &Entity<Store>, cx: &mut VisualTestContext) -> ReviewState {
    store.read_with(cx, |store, cx| {
        store.review.read(cx).of(&store.conversation.as_ref().unwrap().agent_id).clone()
    })
}

/// The tab of the pane, or None while that is closed.
pub fn tab(store: &Entity<Store>, cx: &mut VisualTestContext) -> Option<Tab> {
    Some(review(store, cx)).filter(|review| review.pane_open).map(|review| review.tab)
}

pub fn close_pane(store: &Entity<Store>, cx: &mut VisualTestContext) {
    store.update(cx, |store, cx| {
        let agent = store.conversation.as_ref().unwrap().agent_id.clone();
        store.review.update(cx, |review, cx| review.close_pane(&agent, cx));
    });
    cx.run_until_parked();
}

/// The file that the Files tab shows, with its version and lines.
pub fn opened(store: &Entity<Store>, cx: &mut VisualTestContext) -> (String, Option<String>, (u32, u32)) {
    let OpenFile { path, rev, target } = review(store, cx).files.open.expect("a file is open");
    (path, rev, target.map(|target| (target.start, target.end)).unwrap())
}

#[gpui::test]
fn a_reference_opens_from_messages_and_answers(cx: &mut TestAppContext) {
    let head = "abcdef1";
    let asked = "Look at @src/app.ts:3, #8 and @\"docs/release notes.md\":1-2";
    let said = said(&format!("In @{head}:./src/lib/util.ts:4-9 and `@src/tokens.ts:5`, from #7."));
    let (_harness, store, cx) = open(&[user(asked), said], cx);
    for (label, file) in [
        ("@src/app.ts:3", ("src/app.ts", None, (3, 3))),
        ("@\"docs/release notes.md\":1-2", ("docs/release notes.md", None, (1, 2))),
        ("@abcdef1:./src/lib/util.ts:4-9", ("src/lib/util.ts", Some(head), (4, 9))),
        ("@src/tokens.ts:5", ("src/tokens.ts", None, (5, 5))),
    ] {
        click_label(cx, label);
        assert_eq!(tab(&store, cx), Some(Tab::Files), "{label}");
        let (path, rev, lines) = opened(&store, cx);
        assert_eq!((path.as_str(), rev.as_deref(), lines), file);
        close_pane(&store, cx);
    }
    // The composer still has the focus.
    type_text(cx, "typed");
    assert_eq!(draft_text(&store, cx), "typed");
    for (label, number) in [("#8", 8), ("#7", 7)] {
        click_label(cx, label);
        assert_eq!(tab(&store, cx), Some(Tab::Pr(number)));
        close_pane(&store, cx);
    }
    run_until(&store, cx, |store| store.open_prs().len() == 2);
    assert_eq!(cx.opened_url(), None);
}

#[gpui::test]
fn a_link_to_a_pull_request_opens_it_here_and_its_icon_on_github(cx: &mut TestAppContext) {
    let said =
        said("See [the fix](https://github.com/octo/repo/pull/7) and https://github.com/octo/repo/pull/8");
    let (_harness, store, cx) = open(&[user("Go"), said], cx);
    click_label(cx, "Open #7 on GitHub");
    assert_eq!(cx.opened_url().as_deref(), Some("https://github.com/octo/repo/pull/7"));
    assert_eq!(tab(&store, cx), None);
    click_label(cx, "the fix");
    assert_eq!(tab(&store, cx), Some(Tab::Pr(7)));
    close_pane(&store, cx);
    click_label(cx, "#8");
    assert_eq!(tab(&store, cx), Some(Tab::Pr(8)));
}

#[gpui::test]
fn a_link_that_names_something_else_than_it_opens_says_what_it_opens(cx: &mut TestAppContext) {
    let link = |label: &str| format!("[{label}](https://github.com/octo/repo/pull/8)");
    let labels = ["#7", "@src/app.ts:3", "the fix of #7", "#8 and #7"];
    let said = labels.map(link).join(", ") + ", " + &link("PR #8");
    let (_harness, _, cx) = open(&[user("Go"), self::said(&said)], cx);
    for label in labels {
        assert!(!shows(cx, label), "{label}");
    }
    let count = cx.update(|window, _| window.find_all_by_label("#8").len());
    assert_eq!((count, shows(cx, "PR #8")), (labels.len(), true));
}

#[gpui::test]
fn a_drag_over_references_selects_them(cx: &mut TestAppContext) {
    let (_harness, store, cx) = open(&[user("See @src/app.ts:3 there"), said("In @src/app.ts:4, there")], cx);
    for (label, text) in
        [("@src/app.ts:3", "See @src/app.ts:3 there"), ("@src/app.ts:4", "In @src/app.ts:4, there")]
    {
        let place = place_of(cx, label);
        let (left, right) = (px(80.), px(80.));
        let (start, end) = (place.left() - left, place.right() + right);
        let y = place.center().y;
        assert_eq!(drag(cx, point(start, y), point(end, y)).trim_end(), text);
        // Within it, and to its end from before it.
        for from in [place.left() + px(4.), start] {
            assert_ne!(drag(cx, point(from, y), point(place.right() - px(4.), y)), "");
            assert_eq!(tab(&store, cx), None, "{label}");
        }
        // A click goes on being one after that.
        click_label(cx, label);
        assert_eq!(cx.update(TextSelection::selected_text), "");
        assert_eq!(tab(&store, cx), Some(Tab::Files), "{label}");
        close_pane(&store, cx);
    }
}

#[gpui::test]
fn a_reference_that_wraps_opens_from_each_of_its_rows(cx: &mut TestAppContext) {
    let path = "folder/".repeat(30) + "long.ts";
    let message = format!("First line\n@a.ts:1 and @{path}:4-5, @b.ts:2\nLast @c.ts:3");
    let (_harness, store, cx) = open(&[user(message)], cx);
    let row = bounds(&store, cx, 0);
    // The rows of the text, from the second on.
    let mut found = Vec::new();
    let mut y = row.top() + px(48.);
    while y < row.bottom() {
        for x in [30., 100., 200., 300., 400., 500.] {
            cx.simulate_click(point(row.center().x - px(688. / 2.) + px(128. + x), y), Default::default());
            cx.run_until_parked();
            if tab(&store, cx).is_some() {
                found.push(opened(&store, cx).0);
                close_pane(&store, cx);
                jump(&store, cx, 0);
            }
        }
        y += px(24.);
    }
    let long = found.iter().filter(|found| **found == path).count();
    assert!(long > 12, "{found:?}");
    for (label, path) in [("@a.ts:1", "a.ts"), ("@b.ts:2", "b.ts"), ("@c.ts:3", "c.ts")] {
        click_label(cx, label);
        assert_eq!(opened(&store, cx).0, path);
        close_pane(&store, cx);
    }
}

pub fn edited(path: &str, lines: usize) -> [Value; 2] {
    let added: String = (0..lines).map(|line| format!("+new {line}\n")).collect();
    let patch = format!("@@ -4,3 +4,{} @@\n one\n-two\n{added} four\n", lines + 2);
    [
        answer(2000, json!([call("e", "edit", json!({ "path": path, "edits": [{}] }))])),
        json!({ "role": "toolResult", "toolCallId": "e", "toolName": "edit", "details": { "patch": patch },
            "content": [text("ok")] }),
    ]
}

/// Opens every row that opens, from the first, and scrolls to the one at `ix`.
pub fn unfold(store: &Entity<Store>, cx: &mut VisualTestContext, ix: usize) {
    for _ in 0..2 {
        store.update(cx, |store, cx| {
            let conversation = store.conversation.as_ref().unwrap();
            let closed = rows(conversation).find(|row| row.open == Some(false)).unwrap().key.clone();
            store.set_open(&closed, closed.clone(), true, cx);
        });
        draw(cx);
    }
    jump(store, cx, ix);
}

pub const DIFF: &str = "e:diff";

#[gpui::test]
fn lines_of_an_edit_become_a_reference_to_the_file(cx: &mut TestAppContext) {
    let [asked, result] = edited("/repo/src/my app.ts", 3);
    let (_harness, store, cx) = open(&[user("Go"), asked, result, said("Done")], cx);
    store.update(cx, |store, cx| {
        let conversation = store.conversation.as_mut().unwrap();
        conversation.session.as_mut().unwrap().agent.cwd = "/repo".into();
        conversation.sync(false, cx);
    });
    unfold(&store, cx, 0);
    let mut expected = String::new();
    for (side, from, to, reference) in [
        (Side::New, 5, 7, "@\"src/my app.ts\":5-7 "),
        (Side::Old, 5, 5, "@\"src/my app.ts\":5 "),
        (Side::New, 8, 4, "@\"src/my app.ts\":4-8 "),
    ] {
        pick(cx, DIFF, side, from, to);
        expected += reference;
        assert_eq!(draft_text(&store, cx), expected);
        let (start, end) = (from.min(to), from.max(to));
        assert_eq!(testing::picked(DIFF), Some(LineSelection { side, start, end }), "the row is open");
    }
    // The composer has the focus, and takes back what was added.
    type_text(cx, "why?");
    assert_eq!(draft_text(&store, cx), expected.clone() + "why?");
    press(cx, "secondary-z");
    press(cx, "secondary-z");
    assert_eq!(draft_text(&store, cx), "@\"src/my app.ts\":5-7 @\"src/my app.ts\":5 ");
    press(cx, "backspace backspace");
    assert_eq!(draft_text(&store, cx), "@\"src/my app.ts\":5-7 ");
}

#[gpui::test]
fn a_drag_in_the_transcript_scrolls_it_and_goes_on(cx: &mut TestAppContext) {
    let [asked, result] = edited("src/app.ts", 600);
    let (_harness, store, cx) = open(&[user("Go"), asked, result, said("Done")], cx);
    unfold(&store, cx, 0);
    let from = number(cx, DIFF, Side::New, 6);
    let bottom =
        store.read_with(cx, |store, _| store.conversation.as_ref().unwrap().list.viewport_bounds().bottom());
    let edge = point(from.x, bottom - px(5.));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(edge, MouseButton::Left, Modifiers::default());
    for _ in 0..60 {
        cx.executor().advance_clock(Duration::from_millis(16));
        cx.run_until_parked();
        draw(cx);
    }
    assert_eq!(testing::number(DIFF, Side::New, 6), None, "out of sight");
    cx.simulate_mouse_up(edge, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    let LineSelection { start, end, .. } = testing::picked(DIFF).unwrap();
    assert!(start == 6 && end > 45, "{start}-{end}");
    assert_eq!(draft_text(&store, cx), format!("@src/app.ts:6-{end} "));
    assert_eq!(cx.update(TextSelection::selected_text), "");
}

#[gpui::test]
fn the_changes_of_the_transcript_have_the_size_of_diffs(cx: &mut TestAppContext) {
    let [asked, result] = edited("src/app.ts", 40);
    let (_harness, store, cx) = open(&[user("Go"), asked, result, said("Done")], cx);
    unfold(&store, cx, 0);
    let height = |cx: &mut VisualTestContext| {
        let [first, last] = [6, 16].map(|line| number(cx, DIFF, Side::New, line).y);
        (last - first) / 10.
    };
    assert_eq!(height(cx), px(21.));
    let row = bounds(&store, cx, 2).size.height;
    store.update(cx, |store, cx| {
        store.preferences.update(cx, |preferences, cx| preferences.step_diff_font(true, cx));
    });
    cx.run_until_parked();
    assert_eq!(height(cx), px(22.5));
    // 43 lines.
    assert_eq!(bounds(&store, cx, 2).size.height - row, px(43. * 1.5));
}

#[gpui::test]
fn the_files_card_opens_the_changes(cx: &mut TestAppContext) {
    let edits = (0..7).flat_map(|ix| {
        let [mut asked, mut result] = edited(&format!("src/{ix}.ts"), 1);
        asked["content"][0]["id"] = json!(format!("e{ix}"));
        result["toolCallId"] = json!(format!("e{ix}"));
        [asked, result]
    });
    let messages: Vec<_> = [user("Go")].into_iter().chain(edits).chain([said("Done")]).collect();
    let (_harness, store, cx) = open(&messages, cx);
    for label in ["Modified src/0.ts", "Modified src/4.ts", "2 more files", "Review changes"] {
        click_label(cx, label);
        assert_eq!(tab(&store, cx), Some(Tab::Changes), "{label}");
        // It opens them, and never closes them.
        click_label(cx, label);
        assert_eq!(tab(&store, cx), Some(Tab::Changes), "{label}");
        close_pane(&store, cx);
    }
}

#[gpui::test]
fn the_command_toggles_the_changes_and_the_menu_opens_them(cx: &mut TestAppContext) {
    let (_harness, store, cx) = open(&[user("Go"), said("Done")], cx);
    let run = |cx: &mut VisualTestContext| {
        type_text(cx, "/diff");
        press(cx, "enter");
        assert_eq!(draft_text(&store, cx), "");
        tab(&store, cx)
    };
    assert_eq!(run(cx), Some(Tab::Changes));
    settle(cx);
    assert_eq!(run(cx), None);
    store.update(cx, |store, cx| store.open_pr(7, cx));
    assert_eq!(run(cx), Some(Tab::Changes), "from another tab");
    close_pane(&store, cx);
    for _ in 0..2 {
        cx.update(|window, cx| window.click("session-menu", cx));
        wait(cx, |cx| shows(cx, "Review changes"));
        click_label(cx, "Review changes");
        assert_eq!(tab(&store, cx), Some(Tab::Changes));
    }
}

#[gpui::test]
fn outside_a_repository_the_command_leads_to_the_files(cx: &mut TestAppContext) {
    let harness = Harness::start(&["history"]);
    let cwd = Path::new(&harness.conversations[0].cwd);
    std::fs::remove_dir_all(cwd.join(".git")).ok();
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, harness.conversations[0].id());
    store.update(cx, |store, cx| {
        let session = store.conversation.as_mut().unwrap().session.as_mut().unwrap();
        session.git_status = pi_code_client::protocol::Git::NoRepository;
        cx.notify();
    });
    type_text(cx, "/diff");
    press(cx, "enter");
    settle(cx);
    let is_off = |cx: &mut VisualTestContext, id: &'static str| {
        cx.update(|window, _| window.find(id).disabled() == Some(true))
    };
    assert!(is_off(cx, "tab-Changes") && !is_off(cx, "tab-Files"));
    type_text(cx, "/diff");
    press(cx, "enter");
    assert_eq!(tab(&store, cx), None);
    // Also when it was opened on them.
    open_pane(&store, cx, Tab::Files);
    type_text(cx, "/diff");
    press(cx, "enter");
    assert_eq!(tab(&store, cx), None);
}

#[gpui::test]
fn typing_renders_neither_the_transcript_nor_the_pane(cx: &mut TestAppContext) {
    let (_harness, store, cx) = open(&[user("See @src/app.ts:3"), said("In @src/app.ts:4")], cx);
    open_pane(&store, cx, Tab::Changes);
    // The server can have something to say meanwhile.
    wait(cx, |cx| {
        let before = (TRANSCRIPT.get(), REVIEW.get());
        cx.simulate_input("@a.ts:1 #2");
        cx.simulate_keystrokes("left right backspace backspace backspace");
        assert_eq!(draft_text(&store, cx), "");
        cx.simulate_keystrokes("secondary-a backspace");
        (TRANSCRIPT.get(), REVIEW.get()) == before
    });
}
