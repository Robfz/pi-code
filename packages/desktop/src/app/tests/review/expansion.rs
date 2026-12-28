//! The unchanged lines around the hunks of a diff, shown from the file.

use super::*;
use crate::app::tests::session::{record_notifications, was_notified};
use crate::views::lines::LineSelection;

const PARSER: &str = "src/parser.ts";
const NAME: &str = "Modified src/parser.ts";
const BELOW: &str = "Show 40 more lines below";
const ABOVE: &str = "Show 40 more lines above";
const LINE: f32 = 21.;

/// Clicks the first button on screen with this name.
#[track_caller]
fn click_first(cx: &mut VisualTestContext, label: &str) {
    let place = cx.update(|window, cx| {
        window.render_frame(cx);
        let found = window.find_all_by_label(label);
        found.iter().find(|element| element.visible()).map(|element| element.bounds().center())
    });
    cx.simulate_click(place.expect("it is on screen"), Default::default());
    cx.run_until_parked();
}

fn has_line(cx: &mut VisualTestContext, path: &str, line: u32) -> bool {
    draw(cx);
    testing::number(path, Side::New, line).is_some()
}

/// Changes the file `path` in the conversation's folder.
fn edit(harness: &Harness, path: &str, change: impl Fn(&str) -> String) {
    let path = format!("{}/{path}", harness.conversations[0].cwd);
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, change(&text)).unwrap();
}

/// Opens a tab on a window that records its notifications.
fn open_recorded<'a>(
    harness: &Harness,
    proxy: &Proxy,
    cx: &'a mut TestAppContext,
) -> (Entity<Store>, &'a mut VisualTestContext) {
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    record_notifications(cx);
    let id = harness.conversations[0].id();
    harness.wait_for(id, |s| s.git_status.status().is_some());
    cx.simulate_resize(size(px(1200.), px(800.)));
    select(&store, cx, id);
    open_pane(&store, cx, Tab::Changes);
    (store, cx)
}

#[gpui::test]
fn lines_around_a_change_are_shown_where_they_are_read_from_the_file_once(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_recorded(&harness, &proxy, cx);
    let reads = || proxy.requests("/files/content");
    go_to(cx, NAME);
    scroll_pane(cx, 100.);
    pick(cx, PARSER, Side::New, 7, 7);
    assert!(reads().is_empty(), "only when they are asked for");

    let read = number(cx, PARSER, Side::New, 8);
    click_first(cx, BELOW);
    wait(cx, |cx| has_line(cx, PARSER, 9));
    assert_eq!(number(cx, PARSER, Side::New, 8), read);
    assert_eq!(number(cx, PARSER, Side::New, 9).y, read.y + px(LINE));
    assert_eq!(testing::picked(PARSER), Some(LineSelection { side: Side::New, start: 7, end: 7 }));
    pick(cx, PARSER, Side::New, 8, 10);
    assert!(draft_text(&store, cx).ends_with("@src/parser.ts:8-10 "));

    // From the other side of the gap, over the lines under it.
    scroll_pane(cx, 700.);
    let first = number(cx, PARSER, Side::New, 48);
    assert_eq!(first.y + px(LINE + 28.), number(cx, PARSER, Side::New, 187).y);
    click_first(cx, ABOVE);
    wait(cx, |cx| has_line(cx, PARSER, 147));
    assert_eq!(number(cx, PARSER, Side::New, 48), first);
    assert_eq!(first.y + px(LINE + 28.), number(cx, PARSER, Side::New, 147).y);

    // 98 are left: two steps, then the rest at once, and the hunks are one.
    click_first(cx, BELOW);
    wait(cx, |cx| has_line(cx, PARSER, 49));
    scroll_pane(cx, 800.);
    click_first(cx, BELOW);
    wait(cx, |cx| has_line(cx, PARSER, 89));
    scroll_pane(cx, 800.);
    click_first(cx, "Show the 18 unchanged lines");
    wait(cx, |cx| has_line(cx, PARSER, 135));
    assert_eq!(number(cx, PARSER, Side::New, 128).y + px(LINE), number(cx, PARSER, Side::New, 129).y);
    assert_eq!(reads().len(), 1, "{:?}", reads());
}

#[gpui::test]
fn lines_shown_over_what_is_read_leave_it_in_place(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    // With enough after it to scroll.
    let folder = &harness.conversations[0].cwd;
    std::fs::write(format!("{folder}/zzz.txt"), "line\n".repeat(100)).unwrap();
    let proxy = Proxy::new(&harness);
    let (_, cx) = open_recorded(&harness, &proxy, cx);
    go_to(cx, NAME);
    // The strip over the hunk is the first thing in sight under the header.
    let strip = place_of(cx, ABOVE).top();
    scroll_pane(cx, f32::from(strip - HEADER_HEIGHT) - 36. - 2.);
    let place = number(cx, PARSER, Side::New, 187);
    proxy.hold(Some("/files/content"));
    // Pressed again before the file is there, it is one press.
    for _ in 0..2 {
        click_first(cx, ABOVE);
    }
    proxy.hold(None);
    wait(cx, |cx| {
        scroll_pane(cx, -40.);
        let is_shown = has_line(cx, PARSER, 186);
        scroll_pane(cx, 40.);
        is_shown
    });
    assert_eq!(number(cx, PARSER, Side::New, 187), place);
    assert_eq!(proxy.requests("/files/content").len(), 1);
}

#[gpui::test]
fn the_end_of_a_file_is_offered_until_it_is_shown(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    // Its hunk ends a line before the file does.
    let release = "docs/release notes.md";
    edit(&harness, release, |text| format!("New.\n{}", text.replace("Tokens.", "Nothing else.")));
    let (_, cx) = open_review(&harness, Tab::Changes, cx);
    go_to(cx, "Modified docs/release notes.md");
    click_first(cx, BELOW);
    wait(cx, |cx| has_line(cx, "release notes.md", 5));
    let next = place_of(cx, "Renamed src/old-name.ts → src/new-name.ts").top()
        - place_of(cx, "Modified docs/release notes.md").top();
    assert_eq!(next, px(36. + 5. * LINE + 1.), "no strip is left");

    go_to(cx, NAME);
    // The last one on screen: the other is between the hunks.
    click_label(cx, BELOW);
    wait(cx, |cx| has_line(cx, PARSER, 200));
    assert!(shows(cx, ABOVE));
}

#[gpui::test]
fn what_is_shown_stays_until_the_patch_is_another_one(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let (_, cx) = open_review(&harness, Tab::Changes, cx);
    go_to(cx, NAME);
    click_first(cx, BELOW);
    wait(cx, |cx| has_line(cx, PARSER, 9));
    edit(&harness, "data/words.ts", |text| text.replace("word 20 of", "another 20 of"));
    std::fs::write(format!("{}/another.txt", harness.conversations[0].cwd), "One line\n").unwrap();
    refresh(cx);
    wait(cx, |cx| shows(cx, "Review, 10 changed files"));
    assert!(has_line(cx, PARSER, 9));

    let place = number(cx, PARSER, Side::New, 8);
    edit(&harness, PARSER, |text| text.replace("return 190; // changed", "return 191;"));
    refresh(cx);
    wait(cx, |cx| !has_line(cx, PARSER, 9));
    assert_eq!(number(cx, PARSER, Side::New, 8), place);
}

#[gpui::test]
fn a_file_that_changed_since_loads_the_diff_again(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let proxy = Proxy::new(&harness);
    let (_, cx) = open_recorded(&harness, &proxy, cx);
    go_to(cx, NAME);
    edit(&harness, PARSER, |text| format!("  start();\n{text}"));
    let diffs = proxy.requests("/git/diff").len();
    click_first(cx, BELOW);
    wait(cx, |_| proxy.requests("/git/diff").len() > diffs);
    settle(cx);
    // Its lines are one further, and nothing more of them is shown.
    wait(cx, |cx| testing::number(PARSER, Side::Old, 5).is_some() && has_line(cx, PARSER, 1));
    assert!(!has_line(cx, PARSER, 10));
    click_first(cx, BELOW);
    wait(cx, |cx| has_line(cx, PARSER, 10));
}

#[gpui::test]
fn a_file_that_cannot_be_shown_says_why(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    // Git compares something else than what is on disk.
    let conversation = &harness.conversations[0];
    conversation.git(&["config", "filter.shout.clean", "sed s/changed/CHANGED/"]);
    std::fs::write(format!("{}/.git/info/attributes", conversation.cwd), "words.ts filter=shout\n").unwrap();
    let proxy = Proxy::new(&harness);
    let (_, cx) = open_recorded(&harness, &proxy, cx);
    let path = format!("{}/{PARSER}", conversation.cwd);
    let text = std::fs::read(&path).unwrap();
    go_to(cx, NAME);
    let couldnt = |why: &str| format!("Couldn't show more of {PARSER}: {why}");
    for (content, why) in [(&b"\0"[..], "it is a binary file"), (&[b'a'; 1 << 21], "it is over 1 MB")] {
        std::fs::write(&path, content).unwrap();
        click_first(cx, BELOW);
        wait(cx, |cx| was_notified(cx, &couldnt(why)));
    }
    std::fs::remove_file(&path).unwrap();
    click_first(cx, BELOW);
    wait(cx, |cx| was_notified(cx, &couldnt("src/parser.ts does not exist")));
    // It can be tried again.
    std::fs::write(&path, text).unwrap();
    click_first(cx, BELOW);
    wait(cx, |cx| has_line(cx, PARSER, 9));

    go_to(cx, "Modified data/words.ts");
    let diffs = proxy.requests("/git/diff").len();
    click_first(cx, "Show 40 more lines below");
    wait(cx, |_| proxy.requests("/git/diff").len() > diffs);
    settle(cx);
    let misfit = "The diff of data/words.ts doesn't fit the file.";
    assert!(!was_notified(cx, misfit));
    click_first(cx, "Show 40 more lines below");
    wait(cx, |cx| was_notified(cx, misfit));
    assert_eq!(proxy.requests("/git/diff").len(), diffs + 1);
}

#[gpui::test]
fn the_new_side_of_a_pull_request_is_read_at_its_head(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_recorded(&harness, &proxy, cx);
    store.update(cx, |store, cx| store.open_pr(7, cx));
    wait(cx, |cx| shows(cx, "Go to Added src/cache.ts"));
    let head = store.read_with(cx, |store, _| store.open_prs()[0].head_sha.clone());
    go_to(cx, NAME);
    click_first(cx, BELOW);
    wait(cx, |cx| has_line(cx, PARSER, 24));
    let [read] = &proxy.requests("/files/content")[..] else { panic!("one is read") };
    let rev = read.split_once("&rev=").unwrap().1;
    assert!(head.starts_with(rev), "{read}");
    pick(cx, PARSER, Side::New, 24, 25);
    assert_eq!(draft_text(&store, cx), format!("@{rev}:./src/parser.ts:24-25 "));
}
