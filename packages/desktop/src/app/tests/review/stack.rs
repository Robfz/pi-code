//! The files of a diff under each other, and what stays in place while they change.

use super::*;
use crate::views::renders::{STACK_ROWS, WRAPPED};

const WORDS: &str = "data/words.ts";

/// Writes the file `path` of the conversation's folder, with `change` made to its text.
fn edit(harness: &Harness, path: &str, change: impl Fn(&str) -> String) {
    let path = format!("{}/{path}", harness.conversations[0].cwd);
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, change(&text)).unwrap();
}

/// How far below the header of the pane something is.
fn y(place: Point<Pixels>) -> f32 {
    f32::from(place.y - HEADER_HEIGHT)
}

fn header_y(cx: &mut VisualTestContext, label: &str) -> f32 {
    f32::from(place_of(cx, label).top() - HEADER_HEIGHT)
}

#[gpui::test]
fn the_header_of_the_file_at_the_top_stays_until_the_next_pushes_it_out(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let (_, cx) = open_review(&harness, Tab::Changes, cx);
    go_to(cx, "Modified data/words.ts");
    let header = "Modified data/words.ts";
    let next = "Modified docs/release notes.md";
    assert_eq!(header_y(cx, header), 0.);
    scroll_pane(cx, 100.);
    assert_eq!(header_y(cx, header), 0.);
    let distance = header_y(cx, next) - 20.;
    scroll_pane(cx, distance);
    assert_eq!((header_y(cx, header), header_y(cx, next)), (-16., 20.));
    scroll_pane(cx, 20.);
    assert_eq!(header_y(cx, next), 0.);
}

#[gpui::test]
fn a_file_is_closed_and_opened_from_its_header_and_the_list(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let (_, cx) = open_review(&harness, Tab::Changes, cx);
    let header = "Modified data/words.ts";
    go_to(cx, "Modified data/words.ts");
    scroll_pane(cx, 300.);
    // Closed from the header that stayed, the view goes to where the file is.
    click_label(cx, header);
    assert_eq!(header_y(cx, header), 0.);
    assert_eq!(header_y(cx, "Modified docs/release notes.md"), 37.);
    // It stays closed when the diff is read again.
    edit(&harness, "src/parser.ts", |text| text.replace("return 9;", "return -9;"));
    refresh(cx);
    assert_eq!(header_y(cx, "Modified docs/release notes.md") - header_y(cx, header), 37.);
    // The list opens it.
    go_to(cx, "Modified data/words.ts");
    assert_eq!(header_y(cx, header), 0.);
    number(cx, WORDS, Side::New, 8);
}

#[gpui::test]
fn what_is_read_stays_in_place_when_the_diff_changes(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let (_, cx) = open_review(&harness, Tab::Changes, cx);
    go_to(cx, "Modified data/words.ts");
    scroll_pane(cx, 260.);
    let place = number(cx, WORDS, Side::Old, 1600);

    // A new file before it, and lines before the one read, which move it down in the file.
    std::fs::write(format!("{}/a new file.txt", harness.conversations[0].cwd), "New.\n".repeat(30)).unwrap();
    edit(&harness, WORDS, |text| format!("  \"zero\",\n  \"zero again\",\n{text}"));
    let wrapped = WRAPPED.get();
    refresh(cx);
    assert_eq!(number(cx, WORDS, Side::Old, 1600), place);
    // The line itself changed: as it is, it comes right after, two further than it was.
    assert_eq!(number(cx, WORDS, Side::New, 1602).y, place.y + px(21.));
    // Only the two files that changed were laid out: 30 lines, and three hunks of 8 with 5 more.
    assert_eq!(WRAPPED.get() - wrapped, 30 + 24 + 2 + 3);

    // What was read is gone: the next that is still there stays.
    let next = "Modified docs/release notes.md";
    scroll_pane(cx, 200.);
    let before = header_y(cx, next);
    edit(&harness, WORDS, |text| text.replace(" // changed", ""));
    refresh(cx);
    assert_eq!(header_y(cx, next), before);
}

#[gpui::test]
fn the_line_at_the_top_stays_when_the_text_or_the_window_changes_its_size(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let long = (1..=100).map(|line| format!("{line} {}\n", "words that wrap ".repeat(line % 20)));
    let folder = &harness.conversations[0].cwd;
    std::fs::write(format!("{folder}/wraps.txt"), long.collect::<String>()).unwrap();
    let (_, cx) = open_review(&harness, Tab::Changes, cx);
    go_to(cx, "Untracked wraps.txt");
    scroll_pane(cx, 1500.);
    let first = (1..=100)
        .find(|line| testing::number("wraps.txt", Side::New, *line).is_some_and(|place| y(place) > 36. + 11.))
        .unwrap();
    // Where the line starts, whatever its height.
    let top = |cx: &mut VisualTestContext, line_height: f32| {
        y(number(cx, "wraps.txt", Side::New, first)) - line_height / 2.
    };
    let place = top(cx, 21.);
    cx.simulate_resize(size(px(1500.), px(800.)));
    assert!((top(cx, 21.) - place).abs() <= 1.);
    cx.simulate_resize(size(px(1100.), px(700.)));
    assert!((top(cx, 21.) - place).abs() <= 1.);
    click_label(cx, "Larger diff text");
    assert!((top(cx, 22.4) - place).abs() <= 1.);
}

#[gpui::test]
fn only_what_is_in_sight_of_a_large_diff_is_drawn(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let folder = &harness.conversations[0].cwd;
    for ix in 0..300 {
        std::fs::write(format!("{folder}/file {ix}.txt"), format!("line of {ix}\n").repeat(20)).unwrap();
    }
    let (_, cx) = open_review(&harness, Tab::Changes, cx);
    go_to(cx, "Untracked file 0.txt");
    draw(cx);
    let (rows, wrapped) = (STACK_ROWS.get(), WRAPPED.get());
    scroll_pane(cx, 5000.);
    assert!(STACK_ROWS.get() - rows < 20, "{}", STACK_ROWS.get() - rows);
    assert_eq!(WRAPPED.get(), wrapped);
}

#[gpui::test]
fn a_file_that_only_git_was_told_to_delete_is_there_twice(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let conversation = &harness.conversations[0];
    let (_, cx) = open_review(&harness, Tab::Changes, cx);
    conversation.git(&["rm", "--quiet", "--cached", "src/app.ts"]);
    let (deleted, untracked) = ("Deleted src/app.ts", "Untracked src/app.ts");
    for _ in 0..2 {
        refresh(cx);
        assert!(shows(cx, "Review, 11 changed files"));
        go_to(cx, deleted);
        number(cx, "deleted\0src/app.ts", Side::Old, 3);
        go_to(cx, untracked);
        number(cx, "diff:\0src/app.ts", Side::New, 3);
    }
}

#[gpui::test]
fn a_file_that_git_has_from_now_on_stays_closed(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let (_, cx) = open_review(&harness, Tab::Changes, cx);
    go_to(cx, "Untracked scratch/todo.txt");
    click_label(cx, "Untracked scratch/todo.txt");
    harness.conversations[0].git(&["add", "scratch/todo.txt"]);
    refresh(cx);
    go_to(cx, "Modified docs/release notes.md");
    let next = header_y(cx, "Renamed src/old-name.ts → src/new-name.ts");
    assert_eq!(next - header_y(cx, "Added scratch/todo.txt"), 37.);
}

#[gpui::test]
fn one_file_of_many_that_changes_leaves_the_others_as_they_are(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let folder = &harness.conversations[0].cwd;
    for ix in 0..300 {
        std::fs::write(format!("{folder}/file {ix}.txt"), format!("line of {ix}\n").repeat(20)).unwrap();
    }
    let (store, cx) = open_review(&harness, Tab::Changes, cx);
    go_to(cx, "Untracked file 0.txt");
    scroll_pane(cx, 60.);
    let place = number(cx, "file 0.txt", Side::New, 5);
    edit(&harness, "file 0.txt", |text| format!("{text}Another\n"));
    let (rows, wrapped) = (STACK_ROWS.get(), WRAPPED.get());
    cx.update(|window, cx| window.click("refresh-review", cx));
    // Without the frames that `wait` draws. All the rows are over 900.
    run_until(&store, cx, |_| WRAPPED.get() > wrapped);
    assert!(STACK_ROWS.get() - rows < 300, "{}", STACK_ROWS.get() - rows);
    assert_eq!(WRAPPED.get() - wrapped, 21);
    assert_eq!(number(cx, "file 0.txt", Side::New, 5), place);
}
