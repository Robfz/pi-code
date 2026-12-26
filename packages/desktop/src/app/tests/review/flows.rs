//! What goes from one part to another: from an answer to a file or a pull request, from there to the
//! composer, and from the message sent back again.

use futures_lite::future::block_on;

use super::references::{DIFF, close_pane, edited, open, opened, said, tab, unfold};
use super::*;
use crate::app::tests::turns::user;
use crate::data_dir::TestDir;
use crate::views::lines::LineSelection;

const WORDS: &str = "file:data/words.ts";

fn lines(start: u32, end: u32) -> Option<LineSelection> {
    Some(LineSelection { side: Side::New, start, end })
}

fn is_in_sight(cx: &mut VisualTestContext, view: &str, line: u32) -> bool {
    draw(cx);
    testing::number(view, Side::New, line).is_some()
}

fn prs(store: &Store) -> Vec<u32> {
    store.open_prs().iter().map(|pr| pr.number).collect()
}

fn send(cx: &mut VisualTestContext, words: &str) {
    type_text(cx, words);
    press(cx, "enter");
}

#[gpui::test]
fn a_reference_of_an_answer_leads_to_its_lines_each_time(cx: &mut TestAppContext) {
    // Git takes a tag for what it names, also one that looks like a commit's id.
    let (label, old) = ("@data/words.ts:1600-1603", "@abcdef1:./src/old-name.ts:15");
    let (harness, store, cx) = open(&[user("Where?"), said(&format!("In {label}, before {old}."))], cx);
    harness.conversations[0].git(&["tag", "abcdef1", "HEAD"]);
    click_label(cx, label);
    settle(cx);
    assert_eq!(testing::marked(WORDS), lines(1600, 1603));
    let place = number(cx, WORDS, Side::New, 1601);
    scroll_pane(cx, 6000.);
    assert!(!is_in_sight(cx, WORDS, 1601));
    click_label(cx, label);
    settle(cx);
    assert_eq!((testing::marked(WORDS), number(cx, WORDS, Side::New, 1601)), (lines(1600, 1603), place));

    // The file as it was, under the name it had.
    click_label(cx, old);
    settle(cx);
    assert!(shows(cx, "As committed in abcdef1"));
    assert_eq!(testing::marked("file:src/old-name.ts"), lines(15, 15));
    assert!(is_in_sight(cx, "file:src/old-name.ts", 15));
    type_text(cx, "I see");
    assert_eq!(draft_text(&store, cx), "I see");
}

#[gpui::test]
fn lines_of_a_pull_request_go_into_a_message_and_open_from_it(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    select(&store, cx, harness.conversations[0].id());
    store.update(cx, |store, cx| store.open_pr(7, cx));
    wait(cx, |cx| shows(cx, "Go to Modified src/parser.ts"));
    settle(cx);
    // Lines that its patch doesn't have are of the same version.
    go_to(cx, "Modified src/parser.ts");
    click_label(cx, "Show 40 more lines below");
    wait(cx, |cx| is_in_sight(cx, "src/parser.ts", 186));
    pick(cx, "src/parser.ts", Side::New, 184, 186);
    let reference = draft_text(&store, cx).trim_end().to_owned();
    let head = store.read_with(cx, |store, _| store.open_prs()[0].head_sha.clone());
    let (rev, rest) = reference.trim_start_matches('@').split_once(':').unwrap();
    assert!(head.starts_with(rev) && rest == "./src/parser.ts:184-186", "{reference}");
    send(cx, "why?");
    run_until(&store, cx, |_| !proxy.commands().is_empty());
    assert_eq!(proxy.commands()[0]["message"], format!("{reference} why?"));

    // Fake pi has messages of its own. The commits are the same in every folder, so one can name them.
    let messages = [user(format!("{reference} why?")), said("To be faster, as #7 says.")];
    let (_harness, store, cx) = open(&messages, cx);
    click_label(cx, "#7");
    assert_eq!(tab(&store, cx), Some(Tab::Pr(7)));
    wait(cx, |cx| shows(cx, "Go to Modified src/parser.ts"));
    click_label(cx, &reference);
    settle(cx);
    let file = ("src/parser.ts".to_owned(), Some(rev.to_owned()), (184, 186));
    assert_eq!((opened(&store, cx), tab(&store, cx)), (file, Some(Tab::Files)));
    assert_eq!(testing::marked("file:src/parser.ts"), lines(184, 186));
    assert!(is_in_sight(cx, "file:src/parser.ts", 185));
}

#[gpui::test]
fn the_pull_requests_of_a_message_open_beside_it(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let proxy = Proxy::new(&harness);
    let id = harness.conversations[0].id();
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    select(&store, cx, id);
    send(cx, "Compare #7 with #8");
    run_until(&store, cx, |store| prs(store) == [7, 8]);
    settle(cx);
    wait(cx, |cx| shows(cx, "Merged") && shows(cx, "Added LICENSE"));
    assert_eq!(tab(&store, cx), Some(Tab::Pr(8)));
    assert_eq!(proxy.commands()[0]["message"], "Compare #7 with #8");
    // Where one goes on writing.
    type_text(cx, "and");
    assert_eq!(draft_text(&store, cx), "and");
    click_label(cx, "#7");
    wait(cx, |cx| shows(cx, "Go to Added src/cache.ts"));
}

#[gpui::test]
fn the_pane_and_its_tab_are_there_after_a_restart(cx: &mut TestAppContext) {
    let _folder = TestDir::new("review-restart", cx);
    let harness = Harness::start(&["review", "review"]);
    let [id, other] = [0, 1].map(|ix| harness.conversations[ix].id());
    let (store, cx) = open_review(&harness, Tab::Changes, cx);
    store.update(cx, |store, cx| store.open_pr(7, cx));
    wait(cx, |cx| shows(cx, "Go to Added src/cache.ts"));
    select(&store, cx, other);
    open_pane(&store, cx, Tab::Files);
    select(&store, cx, id);
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();

    let (store, cx) = open_window(&harness, cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    run_until(&store, cx, |store| store.is_open(id) && store.session().is_some());
    wait(cx, |cx| shows(cx, "Go to Added src/cache.ts"));
    assert_eq!(tab(&store, cx), Some(Tab::Pr(7)));
    type_text(cx, "on");
    assert_eq!(draft_text(&store, cx), "on", "the composer has the focus");
    select(&store, cx, other);
    settle(cx);
    assert_eq!(tab(&store, cx), Some(Tab::Files));
    assert!(shows(cx, "Type to search files") && !shows(cx, "#7"));
}

#[gpui::test]
fn each_conversation_shows_its_own_review(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review", "review"]);
    let [id, other] = [0, 1].map(|ix| harness.conversations[ix].id());
    let (store, cx) = open_review(&harness, Tab::Changes, cx);
    store.update(cx, |store, cx| store.open_pr(7, cx));
    wait(cx, |cx| shows(cx, "Go to Added src/cache.ts"));
    select(&store, cx, other);
    assert_eq!(tab(&store, cx), None);
    let words = pi_code_client::refs::CodeRef { path: "data/words.ts".into(), start: 9, end: 9, rev: None };
    store.update(cx, |store, cx| store.open_reference(words, cx));
    settle(cx);
    for _ in 0..2 {
        select(&store, cx, id);
        settle(cx);
        wait(cx, |cx| shows(cx, "Go to Added src/cache.ts"));
        assert!(shows(cx, "#7") && !shows(cx, "Back to search"));
        select(&store, cx, other);
        settle(cx);
        assert!(shows(cx, "Back to search") && !shows(cx, "#7"));
        assert_eq!(testing::marked(WORDS), lines(9, 9));
    }
}

#[gpui::test]
fn what_a_run_changes_shows_when_it_ends(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let (_, cx) = open_review(&harness, Tab::Changes, cx);
    assert!(shows(cx, "Review, 9 changed files"));
    go_to(cx, "Added src/notes.ts");
    let place = number(cx, "src/notes.ts", Side::New, 1);
    let folder = &harness.conversations[0].cwd;
    let text = std::fs::read_to_string(format!("{folder}/src/notes.ts")).unwrap();
    std::fs::write(format!("{folder}/src/notes.ts"), text + "export const note6 = 6;\n").unwrap();
    std::fs::write(format!("{folder}/src/app.ts"), "").unwrap();
    send(cx, "Go");
    wait(cx, |cx| shows(cx, "Review, 10 changed files"));
    settle(cx);
    assert!(is_in_sight(cx, "src/notes.ts", 6));
    assert_eq!(number(cx, "src/notes.ts", Side::New, 1), place);
}

#[gpui::test]
fn in_a_narrow_window_lines_lead_back_to_the_message(cx: &mut TestAppContext) {
    let (_harness, store, cx) = open(&[user("Where?"), said("In @src/app.ts:3-5.")], cx);
    cx.simulate_resize(size(px(800.), px(600.)));
    type_text(cx, "I mean");
    click_label(cx, "@src/app.ts:3-5");
    settle(cx);
    assert!(!shows(cx, "Message"), "the pane is in the conversation's place");
    pick(cx, "file:src/app.ts", Side::New, 4, 4);
    assert!(shows(cx, "Message") && !shows(cx, "Close pane"));
    type_text(cx, "here");
    assert_eq!(draft_text(&store, cx), "I mean @src/app.ts:4 here");
}

#[gpui::test]
fn a_conversation_that_is_closed_takes_its_pane_along(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review", "review"]);
    let [id, other] = [0, 1].map(|ix| harness.conversations[ix].id());
    let (store, cx) = open_review(&harness, Tab::Changes, cx);
    click_label(cx, "Files");
    block_on(harness.api.close_agent(id)).unwrap();
    run_until(&store, cx, |store| store.conversation.is_none());
    assert!(!shows(cx, "Close pane") && !shows(cx, "Message"));
    select(&store, cx, other);
    assert!(!shows(cx, "Close pane"));
    open_pane(&store, cx, Tab::Changes);
    assert!(shows(cx, "Go to Modified data/words.ts"));
}

#[gpui::test]
fn lines_of_an_edit_leave_the_file_beside_it_as_it_is(cx: &mut TestAppContext) {
    let [asked, result] = edited("src/app.ts", 3);
    let (_harness, store, cx) = open(&[user("Go"), asked, result, said("See @data/words.ts:9")], cx);
    click_label(cx, "@data/words.ts:9");
    settle(cx);
    pick(cx, WORDS, Side::New, 11, 12);
    unfold(&store, cx, 0);
    pick(cx, DIFF, Side::New, 5, 6);
    assert_eq!(draft_text(&store, cx), "@data/words.ts:11-12 @src/app.ts:5-6 ");
    draw(cx);
    assert_eq!(testing::marked(WORDS), lines(11, 12));
    assert_eq!(testing::picked(DIFF), lines(5, 6));
    close_pane(&store, cx);
    draw(cx);
    assert_eq!(testing::picked(DIFF), lines(5, 6));
}
