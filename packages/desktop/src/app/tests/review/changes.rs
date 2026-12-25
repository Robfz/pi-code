//! The Changes tab.

use std::cell::Cell;
use std::rc::Rc;

use super::*;
use crate::store::ReviewStale;

/// Adds a file to the folder of a conversation.
fn add_file(harness: &Harness, conversation: usize) {
    let folder = &harness.conversations[conversation].cwd;
    std::fs::write(format!("{folder}/another.txt"), "One line\n").unwrap();
}

#[gpui::test]
fn the_diff_is_read_again_whenever_git_was_while_the_pane_is_open(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review", "review"]);
    let proxy = Proxy::new(&harness);
    let [id, other] = [0, 1].map(|ix| harness.conversations[ix].id());
    for id in [id, other] {
        harness.wait_for(id, |s| s.git_status.status().is_some());
    }
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    let diffs = || proxy.requests("/git/diff").len();
    let stale = Rc::new(Cell::new(false));
    let _listening = cx.update(|_, cx| {
        let stale = stale.clone();
        cx.subscribe(&store, move |_, _: &ReviewStale, _| stale.set(true))
    });

    // The count in the header is of the changes on any tab.
    select(&store, cx, id);
    open_pane(&store, cx, Tab::Files);
    wait(cx, |cx| shows(cx, "Review, 9 changed files"));
    add_file(&harness, 0);
    send_prompt(&store, cx, id);
    wait(cx, |cx| shows(cx, "Review, 10 changed files"));

    select(&store, cx, other);
    stale.set(false);
    let before = diffs();
    add_file(&harness, 1);
    send_prompt(&store, cx, other);
    run_until(&store, cx, |_| stale.get());
    assert_eq!(diffs(), before, "the pane is closed");
    open_pane(&store, cx, Tab::Changes);
    wait(cx, |cx| shows(cx, "Review, 10 changed files"));
    assert_eq!(diffs(), before + 1);
}

#[gpui::test]
fn a_diff_that_cannot_be_read_says_why_and_is_asked_for_again(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let (_, cx) = open_review(&harness, Tab::Changes, cx);
    let git = format!("{}/.git/HEAD", harness.conversations[0].cwd);
    let head = std::fs::read(&git).unwrap();
    std::fs::write(&git, "nonsense").unwrap();
    refresh(cx);
    assert!(shows(cx, "This project isn't a git repository."));
    std::fs::write(&git, head).unwrap();
    refresh(cx);
    wait(cx, |cx| shows(cx, "Go to Modified data/words.ts"));
}
