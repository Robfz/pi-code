//! The Changes tab.

use std::cell::Cell;
use std::rc::Rc;

use super::*;
use crate::store::ReviewStale;
use crate::views::renders::WRAPPED;

/// Opens the Changes tab of the first conversation behind a proxy.
fn open_changes<'a>(
    harness: &Harness,
    proxy: &Proxy,
    cx: &'a mut TestAppContext,
) -> (Entity<Store>, &'a mut VisualTestContext) {
    let id = harness.conversations[0].id();
    harness.wait_for(id, |s| s.git_status.status().is_some());
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    select(&store, cx, id);
    open_pane(&store, cx, Tab::Changes);
    (store, cx)
}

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
    // No other one comes after the first.
    proxy.stall_after(Some("\"git_status\""));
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

#[gpui::test]
fn a_branch_is_compared_with_the_default_one_or_the_one_picked(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let (store, cx) = open_review(&harness, Tab::Changes, cx);
    assert!(!shows(cx, "Fetch") && !shows(cx, "Include uncommitted"));
    click_label(cx, "Branch");
    wait(cx, |cx| shows(cx, "Go to Added src/tokens.ts"));
    assert!(shows(cx, "Base branch: main") && shows(cx, "Go to Deleted src/legacy.ts"));
    assert!(!shows(cx, "Go to Modified data/words.ts"));
    assert!(shows(cx, "Review, 3 changed files"));
    // The one that is on stays on.
    click_label(cx, "Branch");
    assert!(shows(cx, "Base branch: main"));

    // Its new side is HEAD, which the file on disk differs from.
    let head = harness.conversations[0].git(&["rev-parse", "--short", "HEAD"]);
    go_to(cx, "Modified src/parser.ts");
    pick(cx, "src/parser.ts", Side::New, 98, 98);
    assert_eq!(draft_text(&store, cx), format!("@{head}:./src/parser.ts:98 "));

    scroll_pane(cx, -1e6);
    click_label(cx, "Include uncommitted");
    wait(cx, |cx| shows(cx, "Go to Modified data/words.ts"));
    assert!(shows(cx, "Go to Added src/tokens.ts"));

    // Found by a part of its name, picked with the keyboard.
    click_label(cx, "Base branch: main");
    wait(cx, |cx| shows(cx, "release/1.0"));
    assert!(shows(cx, "feature/tokens"));
    type_text(cx, "1.0");
    wait(cx, |cx| !shows(cx, "feature/tokens"));
    press(cx, "enter");
    settle(cx);
    wait(cx, |cx| shows(cx, "Base branch: release/1.0") && shows(cx, "Go to Added src/tokens.ts"));
    assert!(!shows(cx, "main"), "the list is closed");

    // Escape closes the list and nothing else.
    click_label(cx, "Base branch: release/1.0");
    wait(cx, |cx| shows(cx, "main"));
    press(cx, "escape");
    wait(cx, |cx| !shows(cx, "main"));
    click_label(cx, "Uncommitted");
    wait(cx, |cx| shows(cx, "Go to Modified data/words.ts") && !shows(cx, "Fetch"));
    assert!(!shows(cx, "Go to Added src/tokens.ts"));
}

#[gpui::test]
fn another_mode_starts_over_and_drops_what_was_on_its_way(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let proxy = Proxy::new(&harness);
    let id = harness.conversations[0].id();
    let (store, cx) = open_changes(&harness, &proxy, cx);

    // An answer for the mode left isn't shown.
    proxy.hold(Some("/git/diff?base=main"));
    click_label(cx, "Branch");
    wait(cx, |_| !proxy.requests("/git/diff?base=main").is_empty());
    assert!(shows(cx, "Loading") && !shows(cx, "Go to Modified data/words.ts"));
    assert!(shows(cx, "Review, uncommitted changes"), "how many isn't known");
    click_label(cx, "Uncommitted");
    wait(cx, |cx| shows(cx, "Go to Modified data/words.ts"));
    proxy.hold(None);
    settle(cx);
    assert!(shows(cx, "Go to Modified data/words.ts") && !shows(cx, "Go to Added src/tokens.ts"));

    // In the same mode a file stays closed and the place is kept, in another it isn't.
    click_label(cx, "Branch");
    let (file, next) = ("Deleted src/legacy.ts", "Modified src/parser.ts");
    wait(cx, |cx| shows(cx, next));
    let height = |cx: &mut VisualTestContext| f32::from(place_of(cx, next).top() - place_of(cx, file).top());
    let open = height(cx);
    assert!(open > 400.);
    click_label(cx, file);
    assert_eq!(height(cx), 37.);
    scroll_pane(cx, 120.);
    let place = place_of(cx, next);
    refresh(cx);
    assert_eq!((height(cx), place_of(cx, next)), (37., place));
    scroll_pane(cx, -120.);
    click_label(cx, "Uncommitted");
    wait(cx, |cx| shows(cx, "Go to Modified data/words.ts"));
    scroll_pane(cx, 200.);
    store.update(cx, |store, cx| {
        store.review.update(cx, |review, cx| review.set_diff_mode(id, |mode| mode.branch = true, cx));
    });
    wait(cx, |cx| shows(cx, "Branch") && shows(cx, next));
    assert_eq!(height(cx), open);
}

#[gpui::test]
fn a_diff_that_is_the_same_is_neither_sent_nor_drawn_again(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let proxy = Proxy::new(&harness);
    let (_, cx) = open_changes(&harness, &proxy, cx);
    go_to(cx, "Modified data/words.ts");
    let wrapped = WRAPPED.get();
    let place = number(cx, "data/words.ts", Side::New, 8);
    for _ in 0..2 {
        let unchanged = proxy.unchanged();
        refresh(cx);
        assert!(proxy.unchanged() > unchanged);
        assert_eq!((WRAPPED.get(), number(cx, "data/words.ts", Side::New, 8)), (wrapped, place));
    }
    // What stands for one diff doesn't for another.
    scroll_pane(cx, -1e6);
    click_label(cx, "Branch");
    wait(cx, |cx| shows(cx, "Go to Added src/tokens.ts"));
    settle(cx);
    let unchanged = proxy.unchanged();
    click_label(cx, "Uncommitted");
    settle(cx);
    assert!(shows(cx, "Go to Modified data/words.ts"));
    assert_eq!(proxy.unchanged(), unchanged);
}

#[gpui::test]
fn a_fetch_brings_new_branches_or_says_why_it_cannot(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let conversation = &harness.conversations[0];
    let proxy = Proxy::new(&harness);
    let (_, cx) = open_changes(&harness, &proxy, cx);
    click_label(cx, "Branch");
    wait(cx, |cx| shows(cx, "Go to Added src/tokens.ts"));

    let origin = conversation.git(&["config", "remote.origin.url"]);
    conversation.git(&["config", "remote.origin.url", "/nowhere"]);
    click_label(cx, "Fetch");
    let failed = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            let error = window.try_find("error").and_then(|error| error.label().map(str::to_owned));
            error.is_some_and(|error| {
                assert!(!error.contains("\\u{"), "its line breaks are spaces: {error}");
                error.starts_with("Couldn't fetch: git fetch origin failed")
            })
        })
    };
    wait(cx, failed);
    assert!(shows(cx, "Go to Added src/tokens.ts"), "what was there stays");

    // One at a time, and the last failure is over.
    conversation.git(&["config", "remote.origin.url", &origin]);
    proxy.hold(Some("/git/fetch"));
    click_label(cx, "Fetch");
    wait(cx, |cx| !failed(cx));
    assert!(cx.update(|window, _| window.find("fetch-origin").disabled() == Some(true)));
    let diffs = proxy.requests("/git/diff").len();
    proxy.hold(None);
    wait(cx, |_| proxy.requests("/git/diff").len() > diffs);
    settle(cx);
    click_label(cx, "Base branch: main");
    wait(cx, |cx| shows(cx, "next"));
}

#[gpui::test]
fn a_base_that_is_gone_can_be_changed(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let conversation = &harness.conversations[0];
    conversation.git(&["branch", "gone", "main"]);
    let (_, cx) = open_review(&harness, Tab::Changes, cx);
    click_label(cx, "Branch");
    wait(cx, |cx| shows(cx, "Go to Added src/tokens.ts"));
    click_label(cx, "Base branch: main");
    wait(cx, |cx| shows(cx, "gone"));
    click_label(cx, "gone");
    settle(cx);
    wait(cx, |cx| shows(cx, "Base branch: gone") && shows(cx, "Go to Added src/tokens.ts"));

    // An error takes the place of the diff that was there.
    conversation.git(&["branch", "-D", "gone"]);
    refresh(cx);
    assert!(shows(cx, "Couldn't load the diff: unknown branch gone") && shows(cx, "Retry"));
    assert!(!shows(cx, "Go to Added src/tokens.ts"));
    click_label(cx, "Base branch: gone");
    wait(cx, |cx| shows(cx, "gone") && shows(cx, "main"));
    click_label(cx, "main");
    settle(cx);
    wait(cx, |cx| shows(cx, "Go to Added src/tokens.ts"));
}

#[gpui::test]
fn without_a_default_a_base_has_to_be_picked(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let conversation = &harness.conversations[0];
    for branch in ["main", "release/1.0"] {
        conversation.git(&["update-ref", "-d", &format!("refs/remotes/origin/{branch}")]);
    }
    conversation.git(&["symbolic-ref", "--delete", "refs/remotes/origin/HEAD"]);
    conversation.git(&["branch", "-m", "main", "trunk"]);
    let proxy = Proxy::new(&harness);
    let (_, cx) = open_changes(&harness, &proxy, cx);
    // The diff that was on its way isn't of a branch.
    proxy.hold(Some("/git/diff"));
    let diffs = proxy.requests("/git/diff").len();
    cx.update(|window, cx| window.click("refresh-review", cx));
    wait(cx, |_| proxy.requests("/git/diff").len() > diffs);
    std::fs::write(format!("{}/another.txt", conversation.cwd), "One line\n").unwrap();
    click_label(cx, "Branch");
    wait(cx, |cx| shows(cx, "Pick a base branch to compare with."));
    proxy.hold(None);
    settle(cx);
    assert!(shows(cx, "Pick a base branch to compare with."));
    click_label(cx, "Base branch: Pick a branch");
    wait(cx, |cx| shows(cx, "trunk"));
    click_label(cx, "trunk");
    wait(cx, |cx| shows(cx, "Go to Added src/tokens.ts"));
}

#[gpui::test]
fn branches_that_cannot_be_read_are_asked_for_again(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let conversation = &harness.conversations[0];
    let (_, cx) = open_review(&harness, Tab::Changes, cx);
    // Git reads no ref then.
    let packed = format!("{}/.git/packed-refs", conversation.cwd);
    let refs = std::fs::read(&packed).ok();
    std::fs::write(&packed, "nonsense\n").unwrap();
    click_label(cx, "Branch");
    let failed = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            let error = window.try_find("error").and_then(|error| error.label().map(str::to_owned));
            error.is_some_and(|error| error.starts_with("Couldn't load the branches: "))
        })
    };
    wait(cx, failed);
    match refs {
        Some(refs) => std::fs::write(&packed, refs).unwrap(),
        None => std::fs::remove_file(&packed).unwrap(),
    }
    click_label(cx, "Retry");
    wait(cx, |cx| shows(cx, "Go to Added src/tokens.ts"));
}

#[gpui::test]
fn a_clean_tree_leads_to_what_the_branch_changed(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let conversation = &harness.conversations[0];
    conversation.git(&["stash", "--include-untracked", "--quiet"]);
    let (_, cx) = open_review(&harness, Tab::Changes, cx);
    assert!(shows(cx, "No changes"));
    wait(cx, |cx| shows(cx, "Compare with main"));
    // No file is counted. What git said last can be of before.
    let counted =
        cx.update(|window, _| window.find("review-toggle").label().unwrap().contains("changed file"));
    assert!(!counted);
    click_label(cx, "Compare with main");
    wait(cx, |cx| shows(cx, "Go to Added src/tokens.ts"));

    conversation.git(&["checkout", "--quiet", "main"]);
    refresh(cx);
    wait(cx, |cx| shows(cx, "No changes against main"));
}

#[gpui::test]
fn a_conversation_opened_again_has_its_mode(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review", "history"]);
    let [id, other] = [0, 1].map(|ix| harness.conversations[ix].id());
    let (store, cx) = open_review(&harness, Tab::Changes, cx);
    click_label(cx, "Branch");
    wait(cx, |cx| shows(cx, "Base branch: main"));
    click_label(cx, "Base branch: main");
    wait(cx, |cx| shows(cx, "release/1.0"));
    click_label(cx, "release/1.0");
    settle(cx);
    select(&store, cx, other);
    wait(cx, |cx| !shows(cx, "Close pane"));
    select(&store, cx, id);
    wait(cx, |cx| shows(cx, "Base branch: release/1.0") && shows(cx, "Go to Added src/tokens.ts"));
    // The others are read too.
    settle(cx);
    click_label(cx, "Base branch: release/1.0");
    wait(cx, |cx| shows(cx, "main"));
}

#[gpui::test]
fn a_diff_that_cannot_be_read_again_stays_as_it_was(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let proxy = Proxy::new(&harness);
    let (_, cx) = open_changes(&harness, &proxy, cx);
    go_to(cx, "Modified data/words.ts");
    scroll_pane(cx, 60.);
    let (place, wrapped) = (number(cx, "data/words.ts", Side::New, 8), WRAPPED.get());
    let failure = "Couldn't read the diff again: git failed: no luck";

    for fails in [true, false] {
        proxy.fail(Some("/git/diff").filter(|_| fails));
        refresh(cx);
        assert_eq!((number(cx, "data/words.ts", Side::New, 8), WRAPPED.get()), (place, wrapped));
        assert!(shows(cx, "Review, 9 changed files"));
    }

    // It is said over the files, and goes on its own. What is above them has its height before it comes into
    // sight.
    scroll_pane(cx, -1e6);
    let first = "Go to Modified assets/logo.png";
    let above = f32::from(place_of(cx, first).top()) - 60.;
    scroll_pane(cx, above);
    let top = place_of(cx, first).top();
    for fails in [true, false] {
        proxy.fail(Some("/git/diff").filter(|_| fails));
        refresh(cx);
        assert_eq!(place_of(cx, first).top(), top);
        scroll_pane(cx, -20.);
        assert_eq!(place_of(cx, first).top(), top + px(20.));
        assert_eq!(shows(cx, failure), fails);
        scroll_pane(cx, 20.);
    }
    scroll_pane(cx, -1e6);
    assert!(!shows(cx, failure));

    // So does one of a branch when its branches can't be read.
    click_label(cx, "Branch");
    settle(cx);
    let added = "Go to Added src/tokens.ts";
    proxy.fail(Some("/git/branches"));
    refresh(cx);
    let failure = "Couldn't read the branches again: git failed: no luck";
    assert!(shows(cx, failure) && shows(cx, added));
    proxy.fail(None);
    click_label(cx, "Retry");
    settle(cx);
    assert!(!shows(cx, failure) && shows(cx, added));

    // Another diff has nothing to stay.
    proxy.fail(Some("/git/diff"));
    click_label(cx, "Uncommitted");
    settle(cx);
    assert!(shows(cx, "Couldn't load the diff: git failed:\nno luck") && !shows(cx, added));
}
