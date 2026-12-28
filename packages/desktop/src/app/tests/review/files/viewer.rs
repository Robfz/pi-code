//! A file that is open in the Files tab.

use gpui_kit::component::WindowExt as _;
use pi_code_client::refs::CodeRef;

use super::*;
use crate::views::lines::LineSelection;
use crate::views::renders::{LINES, WRAPPED};

const WORDS: &str = "data/words.ts";
const WORDS_VIEW: &str = "file:data/words.ts";

/// Opens lines of a file as a click on a reference does, without waiting for the file.
fn start_opening(
    store: &Entity<Store>,
    cx: &mut VisualTestContext,
    path: &str,
    lines: (u32, u32),
    rev: Option<&str>,
) {
    let (start, end) = lines;
    let reference = CodeRef { path: path.into(), start, end, rev: rev.map(Into::into) };
    store.update(cx, |store, cx| store.open_reference(reference, cx));
}

fn open_lines(store: &Entity<Store>, cx: &mut VisualTestContext, path: &str, lines: (u32, u32)) {
    start_opening(store, cx, path, lines, None);
    settle(cx);
}

fn write(harness: &Harness, path: &str, text: impl AsRef<[u8]>) {
    std::fs::write(format!("{}/{path}", harness.conversations[0].cwd), text).unwrap();
}

fn read(harness: &Harness, path: &str) -> String {
    std::fs::read_to_string(format!("{}/{path}", harness.conversations[0].cwd)).unwrap()
}

fn lines(start: u32, end: u32) -> Option<LineSelection> {
    Some(LineSelection { side: Side::New, start, end })
}

fn marked(cx: &mut VisualTestContext, view: &str) -> Option<LineSelection> {
    draw(cx);
    testing::marked(view)
}

fn is_in_sight(cx: &mut VisualTestContext, view: &str, line: u32) -> bool {
    draw(cx);
    testing::number(view, Side::New, line).is_some()
}

/// The files that the server was asked for.
fn reads(proxy: &Proxy) -> usize {
    proxy.requests("/files/content?").len()
}

fn notifications(cx: &mut VisualTestContext) -> usize {
    cx.update(|window, cx| window.notifications(cx).len())
}

#[gpui::test]
fn the_lines_opened_are_marked_in_the_middle(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let (store, cx) = open_review(&harness, Tab::Changes, cx);
    let middle = |cx: &mut VisualTestContext, first, last| {
        let (first, last) =
            (number(cx, WORDS_VIEW, Side::New, first), number(cx, WORDS_VIEW, Side::New, last));
        f32::from(first.y + last.y) / 2.
    };
    open_lines(&store, cx, WORDS, (1600, 1603));
    assert_eq!(marked(cx, WORDS_VIEW), lines(1600, 1603));
    // The view is under the header of the pane and that of the file.
    let expected = (f32::from(HEADER_HEIGHT) + 36. + 800.) / 2.;
    assert!((middle(cx, 1600, 1603) - expected).abs() <= 1.);

    // The same lines are gone back to.
    scroll_pane(cx, 5000.);
    assert!(!is_in_sight(cx, WORDS_VIEW, 1600));
    open_lines(&store, cx, WORDS, (1600, 1603));
    assert!((middle(cx, 1600, 1603) - expected).abs() <= 1.);
    // Those at the start can't be in the middle, and of more than fit the first are at the top.
    open_lines(&store, cx, WORDS, (2, 2));
    assert!(is_in_sight(cx, WORDS_VIEW, 1));
    open_lines(&store, cx, WORDS, (100, 900));
    assert_eq!(marked(cx, WORDS_VIEW), lines(100, 900));
    assert!(is_in_sight(cx, WORDS_VIEW, 100) && !is_in_sight(cx, WORDS_VIEW, 99));
}

#[gpui::test]
fn picked_lines_name_the_file_as_the_server_does(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let (store, cx) = open_review(&harness, Tab::Changes, cx);
    open_lines(&store, cx, "./src/../data/words.ts", (8, 9));
    assert!(shows(cx, WORDS));
    pick(cx, WORDS_VIEW, Side::New, 12, 14);
    assert_eq!(draft_text(&store, cx), "@data/words.ts:12-14 ");
    assert_eq!(marked(cx, WORDS_VIEW), lines(12, 14), "in the place of those opened");
    type_text(cx, "why?");
    assert_eq!(draft_text(&store, cx), "@data/words.ts:12-14 why?");
}

#[gpui::test]
fn lines_past_the_end_are_told_once(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let (store, cx) = open_review(&harness, Tab::Changes, cx);
    let view = "file:src/app.ts";
    open_lines(&store, cx, "src/app.ts", (3, 4));
    assert_eq!((marked(cx, view), notifications(cx)), (lines(3, 4), 0));
    // The last line ends with a break, which begins no other.
    open_lines(&store, cx, "src/app.ts", (12, 12));
    assert_eq!((marked(cx, view), notifications(cx)), (lines(12, 12), 0));
    open_lines(&store, cx, "src/app.ts", (12, 13));
    assert_eq!((marked(cx, view), notifications(cx)), (None, 1));
    assert!(is_in_sight(cx, view, 12));
    write(&harness, "src/app.ts", "One line\n");
    refresh(cx);
    assert_eq!(notifications(cx), 1);
    open_lines(&store, cx, "src/app.ts", (2, 2));
    assert_eq!(notifications(cx), 2);
}

#[gpui::test]
fn lines_that_no_file_has_do_no_harm(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let (store, cx) = open_review(&harness, Tab::Changes, cx);
    write(&harness, "empty.txt", "");
    let view = "file:src/app.ts";
    for (target, expected) in [
        ((0, 0), lines(1, 1)),
        ((5, 2), lines(2, 5)),
        ((0, u32::MAX), None),
        ((u32::MAX, u32::MAX), None),
        ((u32::MAX, 0), None),
    ] {
        open_lines(&store, cx, "src/app.ts", target);
        assert_eq!(marked(cx, view), expected, "{target:?}");
        open_lines(&store, cx, "empty.txt", target);
        assert!(shows(cx, "This file is empty."));
    }
}

#[gpui::test]
fn what_is_read_stays_in_place_when_the_file_changes(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let proxy = Proxy::new(&harness);
    let id = harness.conversations[0].id();
    harness.wait_for(id, |s| s.git_status.status().is_some());
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    select(&store, cx, id);
    open_lines(&store, cx, WORDS, (1605, 1606));
    scroll_pane(cx, 130.);
    let place = number(cx, WORDS_VIEW, Side::New, 1605);

    // Unchanged, it isn't laid out again. The store says that it may have changed after every run.
    let (wrapped, read_before, unchanged) = (WRAPPED.get(), reads(&proxy), proxy.unchanged());
    send_prompt(&store, cx, id);
    wait(cx, |_| reads(&proxy) > read_before);
    settle(cx);
    assert!(proxy.unchanged() > unchanged);
    assert_eq!((WRAPPED.get(), number(cx, WORDS_VIEW, Side::New, 1605)), (wrapped, place));

    // With lines before it and changes on both sides, it is another line in the same place.
    let text = read(&harness, WORDS).replace("\"word 3000 of", "\"another 3000 of");
    write(&harness, WORDS, format!("// One\n// Two\n{text}"));
    refresh(cx);
    assert_eq!(number(cx, WORDS_VIEW, Side::New, 1607), place);
    assert_eq!(marked(cx, WORDS_VIEW), lines(1607, 1608));

    // What is marked is kept through a change of it, as is the place when the text has another size.
    write(&harness, WORDS, read(&harness, WORDS).replace("word 1605 of", "changed 1605 of"));
    refresh(cx);
    assert_eq!((marked(cx, WORDS_VIEW), number(cx, WORDS_VIEW, Side::New, 1607)), (lines(1607, 1608), place));
    let first = (1..).find(|line| testing::number(WORDS_VIEW, Side::New, *line).is_some()).unwrap();
    click_label(cx, "Larger diff text");
    draw(cx);
    let first_after = (1..).find(|line| testing::number(WORDS_VIEW, Side::New, *line).is_some()).unwrap();
    assert!(first_after.abs_diff(first) <= 1, "{first} {first_after}");
}

#[gpui::test]
fn a_file_is_read_again_when_its_lines_are_opened(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let (store, cx) = open_review(&harness, Tab::Changes, cx);
    open_lines(&store, cx, "src/app.ts", (3, 3));
    // Written during a run, and named by the answer before the run ends.
    write(&harness, "src/app.ts", "line\n".repeat(300));
    open_lines(&store, cx, "src/app.ts", (200, 201));
    assert_eq!((marked(cx, "file:src/app.ts"), notifications(cx)), (lines(200, 201), 0));
    assert!(is_in_sight(cx, "file:src/app.ts", 200));
}

#[gpui::test]
fn a_file_in_a_commit_is_read_once(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let conversation = &harness.conversations[0];
    let head = conversation.git(&["rev-parse", "--short", "HEAD"]);
    let proxy = Proxy::new(&harness);
    harness.wait_for(conversation.id(), |s| s.git_status.status().is_some());
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    select(&store, cx, conversation.id());

    // It was renamed since, and isn't on disk.
    let view = "file:src/old-name.ts";
    start_opening(&store, cx, "src/old-name.ts", (15, 15), Some(&head));
    settle(cx);
    assert_eq!(marked(cx, view), lines(15, 15));
    assert!(shows(cx, &format!("As committed in {head}")));
    pick(cx, view, Side::New, 3, 4);
    assert_eq!(draft_text(&store, cx), format!("@{head}:./src/old-name.ts:3-4 "));

    // Nothing reads it again, nor opening other lines of it.
    let diffs = || proxy.requests("/git/diff").len();
    let before = diffs();
    refresh(cx);
    send_prompt(&store, cx, conversation.id());
    wait(cx, |_| diffs() > before);
    start_opening(&store, cx, "src/old-name.ts", (20, 21), Some(&head));
    settle(cx);
    assert_eq!((marked(cx, view), reads(&proxy)), (lines(20, 21), 1));

    // On disk there is none, which is another file to read.
    open_lines(&store, cx, "src/old-name.ts", (15, 15));
    assert!(shows(cx, "This file no longer exists.") && !shows(cx, &format!("As committed in {head}")));
    // One that failed is read again.
    start_opening(&store, cx, "src/none.ts", (1, 1), Some(&head));
    settle(cx);
    assert!(shows(cx, &format!("This file isn't in version {head}.")));
    let before = reads(&proxy);
    refresh(cx);
    assert_eq!(reads(&proxy), before + 1);
}

#[gpui::test]
fn a_file_that_cannot_be_shown_says_why(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let (store, cx) = open_review(&harness, Tab::Changes, cx);
    write(&harness, "empty.txt", "");
    for (path, message) in [
        ("assets/logo.png", "Binary file, not shown."),
        ("scratch/large.log", "This file is too large to show (over 1 MB)."),
        ("empty.txt", "This file is empty."),
        ("src/old.ts", "This file no longer exists."),
        ("src", "This file no longer exists."),
        ("../outside.ts", "Couldn't load the file: ../outside.ts is outside the project"),
    ] {
        open_lines(&store, cx, path, (1, 1));
        assert!(shows(cx, message), "{path}");
    }
    assert!(shows(cx, "Retry"));

    // Lines opened in a file that comes later are shown then.
    open_lines(&store, cx, "later.ts", (2, 2));
    write(&harness, "later.ts", "one\r\ntwo\r\n");
    refresh(cx);
    assert_eq!(marked(cx, "file:later.ts"), lines(2, 2));

    // Only what is in a commit needs a repository.
    std::fs::remove_dir_all(format!("{}/.git", harness.conversations[0].cwd)).unwrap();
    start_opening(&store, cx, "src/app.ts", (1, 1), Some("3f2a9c1"));
    settle(cx);
    assert!(shows(cx, "This project isn't a git repository."));
    open_lines(&store, cx, "src/app.ts", (1, 1));
    assert_eq!(marked(cx, "file:src/app.ts"), lines(1, 1));
}

#[gpui::test]
fn another_file_shows_nothing_of_the_one_before(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let proxy = Proxy::new(&harness);
    let id = harness.conversations[0].id();
    harness.wait_for(id, |s| s.git_status.status().is_some());
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    select(&store, cx, id);
    open_lines(&store, cx, "src/app.ts", (3, 3));

    proxy.hold(Some("words.ts"));
    start_opening(&store, cx, WORDS, (1600, 1600), None);
    wait(cx, |_| reads(&proxy) == 2);
    draw(cx);
    let drawn = LINES.get();
    assert!(shows(cx, "Loading") && shows(cx, WORDS) && !shows(cx, "src/app.ts"));
    assert_eq!(LINES.get(), drawn);
    // The lines opened last count, whichever answer comes first.
    start_opening(&store, cx, WORDS, (40, 41), None);
    proxy.hold(None);
    settle(cx);
    assert_eq!(marked(cx, WORDS_VIEW), lines(40, 41));

    // Back in the search and with the same file again, it is read anew.
    click_label(cx, "Back to search");
    open_lines(&store, cx, WORDS, (50, 50));
    assert_eq!(marked(cx, WORDS_VIEW), lines(50, 50));
}

#[gpui::test]
fn only_what_is_in_sight_of_a_large_file_is_drawn(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let (store, cx) = open_review(&harness, Tab::Changes, cx);
    let text: String = (1..=30_000).map(|line| format!("const value{line} = {line};\n")).collect();
    write(&harness, "large.ts", text);
    open_lines(&store, cx, "large.ts", (20_000, 20_001));
    draw(cx);
    let (drawn, wrapped) = (LINES.get(), WRAPPED.get());
    scroll_pane(cx, 3000.);
    assert!(LINES.get() - drawn < 100, "{}", LINES.get() - drawn);
    assert_eq!(WRAPPED.get(), wrapped);

    // As is one that is a single line, which keeps its place too.
    write(&harness, "line.js", "x = 1; ".repeat(100_000));
    open_lines(&store, cx, "line.js", (1, 1));
    scroll_pane(cx, 3000.);
    let drawn = LINES.get();
    scroll_pane(cx, 300.);
    assert!(LINES.get() - drawn < 100, "{}", LINES.get() - drawn);

    // And one that is a single character.
    for text in ["a".to_owned() + &"\u{301}".repeat(200_000), "👩\u{200d}".repeat(50_000) + "👩"] {
        write(&harness, "line.js", &text);
        refresh(cx);
        let drawn = LINES.get();
        draw(cx);
        assert!((30..100).contains(&(LINES.get() - drawn)), "{}", LINES.get() - drawn);
    }
}

#[gpui::test]
fn a_file_that_cannot_be_read_again_stays_as_it_was(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let proxy = Proxy::new(&harness);
    let id = harness.conversations[0].id();
    harness.wait_for(id, |s| s.git_status.status().is_some());
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    select(&store, cx, id);
    open_lines(&store, cx, WORDS, (1605, 1606));
    scroll_pane(cx, 130.);
    let (place, wrapped) = (number(cx, WORDS_VIEW, Side::New, 1605), WRAPPED.get());

    let failure = "Couldn't read the file again: git failed: no luck";
    proxy.fail(Some("/files/content?"));
    refresh(cx);
    let line = place_of(cx, failure).size.height + px(13.);
    assert_eq!(number(cx, WORDS_VIEW, Side::New, 1605).y, place.y + line, "all of it is under the line");
    assert_eq!((marked(cx, WORDS_VIEW), WRAPPED.get()), (lines(1605, 1606), wrapped));
    // Lines that it has are gone to, and others wait for it.
    open_lines(&store, cx, WORDS, (40, 41));
    assert_eq!(marked(cx, WORDS_VIEW), lines(40, 41));
    open_lines(&store, cx, WORDS, (3201, 3201));
    assert_eq!((marked(cx, WORDS_VIEW), notifications(cx)), (lines(40, 41), 0));

    proxy.fail(None);
    write(&harness, WORDS, read(&harness, WORDS) + "// The last one\n");
    click_label(cx, "Retry");
    settle(cx);
    assert!(!shows(cx, failure));
    assert_eq!(marked(cx, WORDS_VIEW), lines(3201, 3201));

    // That it is gone is true of the file.
    std::fs::remove_file(format!("{}/{WORDS}", harness.conversations[0].cwd)).unwrap();
    refresh(cx);
    assert!(shows(cx, "This file no longer exists."));
    // It isn't known to be there again.
    proxy.fail(Some("/files/content?"));
    refresh(cx);
    assert!(shows(cx, "Couldn't load the file: git failed:\nno luck"));
}
