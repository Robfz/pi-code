//! The tabs of pull requests.

use futures_lite::future::block_on;
use gpui_kit::component::WindowExt as _;

use super::*;
use crate::app::tests::composer::png;
use crate::app::tests::recording::Recording;
use crate::views::renders::DOWNLOADED;

const PARSER: &str = "Modified src/parser.ts";
const CACHE: &str = "Added src/cache.ts";

/// Opens a `review` conversation behind a proxy, with these pull requests, on the tab of the first.
fn open_prs<'a>(
    harness: &Harness,
    proxy: &Proxy,
    numbers: &[u32],
    cx: &'a mut TestAppContext,
) -> (Entity<Store>, &'a mut VisualTestContext) {
    let id = harness.conversations[0].id();
    harness.wait_for(id, |s| s.git_status.status().is_some());
    for number in numbers {
        block_on(harness.api.open_pr(id, *number)).unwrap();
    }
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    select(&store, cx, id);
    run_until(&store, cx, |store| store.open_prs().len() == numbers.len());
    open_pane(&store, cx, Tab::Pr(numbers[0]));
    (store, cx)
}

/// The tab that the pane shows.
fn shown(store: &Entity<Store>, cx: &mut VisualTestContext) -> Tab {
    store.read_with(cx, |store, cx| {
        let agent = &store.conversation.as_ref().unwrap().agent_id;
        store.review.read(cx).of(agent).tab_of(store.open_prs(), true)
    })
}

/// Whether the button with this id takes no click. None when it isn't there.
fn is_off(cx: &mut VisualTestContext, id: &'static str) -> Option<bool> {
    draw(cx);
    cx.update(|window, _| Some(window.try_find(id)?.disabled() == Some(true)))
}

fn is_closing(cx: &mut VisualTestContext, number: u32) -> bool {
    draw(cx);
    let label = format!("Close #{number}");
    cx.update(|window, _| window.find_all_by_label(&label)[0].disabled() == Some(true))
}

fn failures(cx: &mut VisualTestContext) -> usize {
    cx.update(|window, cx| window.notifications(cx).len())
}

fn top(cx: &mut VisualTestContext, label: &str) -> Pixels {
    place_of(cx, label).top()
}

/// How often the diff of a pull request was asked for.
fn diffs(proxy: &Proxy) -> usize {
    proxy.requests("/git/diff?pr=").len()
}

/// A description of over 4 KB, which is parsed in the background, with code that gets colours.
fn long_body(sections: usize) -> String {
    let text = "Some words that wrap over the lines of the pane. ".repeat(12);
    format!("## A section\n\n{text}\n\n```ts\nconst a = 1;\nconst b = 2;\n```\n\n").repeat(sections)
}

#[gpui::test]
fn a_pull_request_has_a_tab_until_it_is_closed(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let (store, cx) = open_review(&harness, Tab::Changes, cx);
    store.update(cx, |store, cx| store.open_pr(7, cx));
    draw(cx);
    assert!(shows(cx, "#7") && shows(cx, "Loading"));
    wait(cx, |cx| shows(cx, "Go to Added src/cache.ts"));
    // Its head isn't on disk, so the reference names it.
    let head = store.read_with(cx, |store, _| store.open_prs()[0].head_sha.clone());
    go_to(cx, CACHE);
    pick(cx, "src/cache.ts", Side::New, 2, 4);
    let text = draft_text(&store, cx);
    let (rev, rest) = text.trim_start_matches('@').split_once(':').unwrap();
    assert!(head.starts_with(rev) && rest == "./src/cache.ts:2-4 ", "{text}");

    click_label(cx, "Close #7");
    wait(cx, |cx| !shows(cx, "#7"));
    assert!(shows(cx, "Go to Modified data/words.ts"), "back on Changes");
}

#[gpui::test]
fn the_header_says_what_the_pull_request_is_and_stays_above_its_files(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let title = "A title that is far longer than what there is room for ".repeat(4);
    harness.conversations[0].edit_pr(7, "title", &title);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_prs(&harness, &proxy, &[7, 8, 9], cx);
    assert!(shows(cx, "Open") && !shows(cx, "Outdated"));
    harness.conversations[0].push_to_pr(7);
    block_on(harness.api.poll_prs(harness.conversations[0].id())).unwrap();
    wait(cx, |cx| shows(cx, "Outdated"));

    // At its narrowest beside the conversation, only the title gives way.
    cx.simulate_resize(size(px(1024.), px(800.)));
    let pane = cx.update(|window, _| window.find("review-pane").bounds());
    assert_eq!(pane.size.width, px(372.));
    let parts = ["#7 on GitHub", "Open", "Outdated", "Refresh", "Open on GitHub"];
    let places = parts.map(|part| place_of(cx, part));
    for (part, place) in parts.iter().zip(&places) {
        assert!(place.left() >= pane.left() && place.right() <= pane.right(), "{part}: {place:?}");
        assert!(place.size.width > px(10.) && place.bottom() <= HEADER_HEIGHT + px(36.), "{part}: {place:?}");
    }
    assert!(places[0].right() + px(20.) < places[1].left(), "some of the title shows");
    scroll_pane(cx, 600.);
    assert_eq!(parts.map(|part| place_of(cx, part)), places);
    assert_eq!(top(cx, CACHE), HEADER_HEIGHT + px(36.), "its files are under it");

    for part in ["#7 on GitHub", "Open on GitHub"] {
        click_label(cx, part);
        assert_eq!(cx.opened_url().as_deref(), Some("https://github.com/octo/repo/pull/7"));
    }
    for (number, state) in [(8, "Merged"), (9, "Closed")] {
        open_pane(&store, cx, Tab::Pr(number));
        assert!(shows(cx, state) && !shows(cx, "Outdated"));
    }
}

#[gpui::test]
fn how_much_changed_is_at_the_end_of_its_line(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_prs(&harness, &proxy, &[7], cx);
    for (tab, totals) in [(Tab::Pr(7), "3 files +43 −3"), (Tab::Changes, "9 files +13 −15")] {
        open_pane(&store, cx, tab);
        let pane = cx.update(|window, _| window.find("review-pane").bounds());
        assert_eq!(place_of(cx, totals).right(), pane.right() - px(12.), "{tab:?}");
    }
}

#[gpui::test]
fn a_pull_request_that_cannot_be_opened_leaves_its_reason_and_the_changes(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_prs(&harness, &proxy, &[7], cx);
    proxy.hold(Some("\"number\":5"));
    store.update(cx, |store, cx| store.open_pr(5, cx));
    assert!(shows(cx, "#5") && shows(cx, "Loading") && !shows(cx, "Description"));
    assert_eq!(is_off(cx, "refresh-review"), Some(true));
    proxy.hold(None);
    wait(cx, |cx| !shows(cx, "#5"));
    settle(cx);
    assert!(shows(cx, "Go to Modified data/words.ts"));
    assert_eq!(failures(cx), 1);
}

#[gpui::test]
fn a_refresh_runs_once_and_shows_the_new_commits(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let proxy = Proxy::new(&harness);
    let (_, cx) = open_prs(&harness, &proxy, &[7], cx);
    let asked = || proxy.requests("/refresh").len();
    let id = harness.conversations[0].id();
    let pushed = |cx: &mut VisualTestContext| {
        harness.conversations[0].push_to_pr(7);
        block_on(harness.api.poll_prs(id)).unwrap();
        wait(cx, |cx| shows(cx, "Outdated"));
    };
    for (round, button) in [(1, "refresh-pr"), (2, "refresh-review")] {
        pushed(cx);
        proxy.hold(Some("/refresh"));
        cx.update(|window, cx| window.click(button, cx));
        cx.run_until_parked();
        assert_eq!(is_off(cx, "refresh-pr"), Some(true));
        for button in ["refresh-pr", "refresh-review"] {
            let place = cx.update(|window, _| window.find(button).bounds().center());
            cx.simulate_click(place, Default::default());
        }
        proxy.hold(None);
        wait(cx, |cx| !shows(cx, "Outdated"));
        settle(cx);
        wait(cx, |cx| shows(cx, ["Go to Added pushed-3.txt", "Go to Added pushed-4.txt"][round - 1]));
        assert_eq!((asked(), diffs(&proxy)), (round, round + 1));
    }

    // What git says of a failure is shown, and it can be tried again.
    pushed(cx);
    harness.conversations[0].git(&["remote", "rename", "origin", "gone"]);
    cx.update(|window, cx| window.click("refresh-pr", cx));
    wait(cx, |cx| failures(cx) == 1);
    assert!(shows(cx, "Outdated") && shows(cx, "Go to Added pushed-4.txt"));
    assert_eq!(is_off(cx, "refresh-pr"), Some(false));
    harness.conversations[0].git(&["remote", "rename", "gone", "origin"]);
    cx.update(|window, cx| window.click("refresh-pr", cx));
    wait(cx, |cx| shows(cx, "Go to Added pushed-5.txt"));
    assert_eq!(failures(cx), 1);
}

#[gpui::test]
fn the_old_diff_stays_until_the_new_one_is_there_and_so_does_its_place(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let proxy = Proxy::new(&harness);
    let (_, cx) = open_prs(&harness, &proxy, &[7], cx);
    // The first file is closed, and the last one read halfway.
    click_label(cx, "Modified docs/release notes.md");
    go_to(cx, PARSER);
    scroll_pane(cx, 60.);
    let place = number(cx, "src/parser.ts", Side::Old, 180);

    harness.conversations[0].push_to_pr(7);
    proxy.hold(Some("/git/diff?pr="));
    cx.update(|window, cx| window.click("refresh-review", cx));
    wait(cx, |_| diffs(&proxy) == 2);
    assert!(READING.get() && shows(cx, PARSER) && !shows(cx, "Loading"));
    assert_eq!(number(cx, "src/parser.ts", Side::Old, 180), place);
    proxy.hold(None);
    settle(cx);
    assert_eq!(number(cx, "src/parser.ts", Side::Old, 180), place);
    scroll_pane(cx, -1e6);
    wait(cx, |cx| shows(cx, "Go to Added pushed-3.txt"));
    let closed = top(cx, "Added pushed-3.txt") - top(cx, "Modified docs/release notes.md");
    assert_eq!(closed, px(37.));
}

#[gpui::test]
fn another_title_state_or_description_shows_without_reading_the_diff(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_prs(&harness, &proxy, &[7], cx);
    let height = |cx: &mut VisualTestContext| place_of(cx, "Description").size.height;
    let before = height(cx);
    for (field, value) in [("title", "Another title"), ("state", "CLOSED"), ("body", " \n")] {
        harness.conversations[0].edit_pr(7, field, value);
    }
    refresh(cx);
    wait(cx, |cx| shows(cx, "Closed"));
    run_until(&store, cx, |store| store.open_prs()[0].title == "Another title");
    assert!(shows(cx, "Go to Added src/cache.ts"));
    assert!(height(cx) < before, "No description");
    assert_eq!(diffs(&proxy), 1);
}

#[gpui::test]
fn the_files_come_once_a_long_description_has_its_height(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    harness.conversations[0].edit_pr(7, "body", &long_body(8));
    let proxy = Proxy::new(&harness);
    let (_, cx) = open_prs(&harness, &proxy, &[7], cx);
    let height = place_of(cx, "Description").size.height;
    assert!(height > px(1500.), "{height:?}");
    for _ in 0..3 {
        cx.run_until_parked();
        draw(cx);
        assert_eq!(place_of(cx, "Description").size.height, height, "the colours of code change nothing");
    }

    // It becomes shorter, then longer, while a file is read: that stays, also when what is above it comes
    // back into sight.
    for sections in [3, 12] {
        let name = "Go to Modified docs/release notes.md";
        scroll_pane(cx, -1e6);
        let height = place_of(cx, "Description").size.height;
        scroll_pane(cx, f32::from(height) + 10.);
        let place = top(cx, name);
        assert!(!shows(cx, "Description"));
        harness.conversations[0].edit_pr(7, "body", &long_body(sections));
        cx.update(|window, cx| window.click("refresh-review", cx));
        settle(cx);
        wait(cx, |cx| {
            assert_eq!(top(cx, name), place);
            scroll_pane(cx, -40.);
            let is_new = place_of(cx, "Description").size.height != height;
            assert_eq!(top(cx, name), place + px(40.));
            scroll_pane(cx, 40.);
            is_new
        });
    }
}

#[gpui::test]
fn an_image_that_loads_above_what_is_read_moves_nothing(cx: &mut TestAppContext) {
    let image = "![x](https://images.example/a.png)";
    DOWNLOADED.set(Some(png(100, 300)));
    let recording = Recording::session(&[("user", "Go".to_owned()), ("assistant", image.to_owned())]);
    let harness = Harness::start(&[&format!("review:{}", recording.path())]);
    harness.conversations[0].edit_pr(7, "body", &format!("{image}\n\n{}", long_body(3)));
    let proxy = Proxy::new(&harness);
    let (_, cx) = open_prs(&harness, &proxy, &[7], cx);
    let before = place_of(cx, "Description").size.height;
    let name = "Go to Modified docs/release notes.md";
    scroll_pane(cx, f32::from(before) + 10.);
    let place = top(cx, name);
    // The answer has the same image, so this click loads both.
    assert!(!shows(cx, "Description"));
    click_label(cx, "Load image “x” from images.example");
    wait(cx, |cx| !shows(cx, "Load image “x” from images.example"));
    assert_eq!(top(cx, name), place);
    scroll_pane(cx, -40.);
    assert_eq!(top(cx, name), place + px(40.));
    assert!(place_of(cx, "Description").size.height > before + px(200.));
}

#[gpui::test]
fn a_hostile_description_stays_in_its_place(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let body = [
        "> ".repeat(3000) + "deep",
        "<b>".repeat(3000),
        "w".repeat(5000),
        format!("| {} |\n|{}|", "a | ".repeat(60), "-|".repeat(61)),
        "![x](https://images.example/a.png) [a](javascript:alert(1)) #8 @src/app.ts:3".to_owned(),
    ];
    harness.conversations[0].edit_pr(7, "body", &body.join("\n\n"));
    harness.conversations[0].edit_pr(7, "title", &format!("a\u{202e}b {}", "w".repeat(250)));
    let proxy = Proxy::new(&harness);
    let (_, cx) = open_prs(&harness, &proxy, &[7], cx);
    let pane = cx.update(|window, _| window.find("review-pane").bounds());
    let description = place_of(cx, "Description");
    assert!(description.left() >= pane.left() && description.right() <= pane.right(), "{description:?}");
    scroll_pane(cx, f32::from(description.size.height) - 100.);
    assert!(shows(cx, "Go to Added src/cache.ts"));
    assert!(shows(cx, "Load image “x” from images.example"), "it isn't fetched on its own");
    assert!(!shows(cx, "Open #8 on GitHub"), "references are text");
}

#[gpui::test]
fn a_diff_that_fails_says_why_and_is_read_again(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let conversation = &harness.conversations[0];
    let proxy = Proxy::new(&harness);
    let id = conversation.id();
    harness.wait_for(id, |s| s.git_status.status().is_some());
    block_on(harness.api.open_pr(id, 7)).unwrap();
    conversation.git(&["config", "diff.renameLimit", "nonsense"]);
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    select(&store, cx, id);
    open_pane(&store, cx, Tab::Pr(7));
    assert!(shows(cx, "Description") && shows(cx, "Retry"));
    click_label(cx, "Retry");
    settle(cx);
    assert!(shows(cx, "Retry"), "it fails again");

    // Refresh reads it again too, though the commits are the same.
    conversation.git(&["config", "--unset", "diff.renameLimit"]);
    refresh(cx);
    wait(cx, |cx| shows(cx, "Go to Added src/cache.ts"));
    assert!(!shows(cx, "Retry"));
}

#[gpui::test]
fn a_folder_that_is_no_repository_any_more_is_told_of(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_prs(&harness, &proxy, &[7, 8], cx);
    std::fs::write(format!("{}/.git/HEAD", harness.conversations[0].cwd), "nonsense").unwrap();
    open_pane(&store, cx, Tab::Pr(8));
    assert!(shows(cx, "Description") && shows(cx, "This project isn't a git repository."));
}

#[gpui::test]
fn a_pull_request_without_changes_says_so(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let conversation = &harness.conversations[0];
    let origin = conversation.git(&["ls-remote", "--get-url", "origin"]);
    let main = conversation.git(&["rev-parse", "origin/main"]);
    conversation.git(&["--git-dir", &origin, "update-ref", "refs/pull/9/head", &main]);
    let proxy = Proxy::new(&harness);
    let (_, cx) = open_prs(&harness, &proxy, &[9], cx);
    assert!(shows(cx, "Description") && shows(cx, "No changes in this PR"));
}

#[gpui::test]
fn closing_takes_one_request_and_leaves_the_tab_shown(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_prs(&harness, &proxy, &[7, 8, 9], cx);
    // With room for all the tabs.
    cx.simulate_resize(size(px(1600.), px(800.)));
    proxy.hold(Some("DELETE"));
    click_label(cx, "Close #8");
    assert!(is_closing(cx, 8) && !is_closing(cx, 7) && shows(cx, "#8"));
    click_label(cx, "Close #8");
    proxy.hold(None);
    wait(cx, |cx| !shows(cx, "#8"));
    assert_eq!((shown(&store, cx), proxy.requests("DELETE").len()), (Tab::Pr(7), 1));
}

#[gpui::test]
fn a_tab_stays_when_its_pull_request_cannot_be_closed(cx: &mut TestAppContext) {
    let mut harness = Harness::start(&["review"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_prs(&harness, &proxy, &[7], cx);
    harness.stop();
    click_label(cx, "Close #7");
    wait(cx, |cx| failures(cx) == 1);
    assert!(shows(cx, "#7") && !is_closing(cx, 7));
    assert_eq!(shown(&store, cx), Tab::Pr(7));
}

#[gpui::test]
fn the_tab_shown_is_in_sight_among_many(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review", "review"]);
    let proxy = Proxy::new(&harness);
    let other = harness.conversations[1].id();
    harness.wait_for(other, |s| s.git_status.status().is_some());
    for number in [9, 8, 7] {
        block_on(harness.api.open_pr(other, number)).unwrap();
    }
    let (store, cx) = open_prs(&harness, &proxy, &[7, 8, 9], cx);
    cx.simulate_resize(size(px(1024.), px(800.)));
    let strip = cx.update(|window, _| window.find("smaller-diff-text").bounds().left());
    let is_in_sight = |cx: &mut VisualTestContext, number: u32| {
        settle(cx);
        let pane = cx.update(|window, _| window.find("review-pane").bounds());
        let [tab, close] =
            [format!("#{number}"), format!("Close #{number}")].map(|label| place_of(cx, &label));
        assert!(tab.left() >= pane.left() && close.right() <= strip, "{tab:?} {close:?}");
    };
    // It is still when there is less room for the strip than when it was picked.
    cx.simulate_resize(size(px(1700.), px(800.)));
    open_pane(&store, cx, Tab::Pr(9));
    cx.simulate_resize(size(px(1024.), px(800.)));
    is_in_sight(cx, 9);
    open_pane(&store, cx, Tab::Changes);
    assert!(place_of(cx, "Changes").left() > px(652.));
    // The same number has another place in another conversation.
    open_pane(&store, cx, Tab::Pr(7));
    is_in_sight(cx, 7);
    select(&store, cx, other);
    open_pane(&store, cx, Tab::Pr(7));
    is_in_sight(cx, 7);

    // The arrows lead to a tab, which comes into sight, and Enter opens it.
    click_label(cx, "#7");
    press(cx, "home");
    draw(cx);
    assert!(place_of(cx, "Changes").left() > px(652.));
    press(cx, "enter");
    assert_eq!(shown(&store, cx), Tab::Changes);
    press(cx, "end enter");
    is_in_sight(cx, 7);
    assert_eq!(shown(&store, cx), Tab::Pr(7));
}

#[gpui::test]
fn the_pull_requests_are_those_of_the_session(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review:dev/session.jsonl"]);
    let id = harness.conversations[0].id();
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_prs(&harness, &proxy, &[7], cx);
    let session = |cx: &mut VisualTestContext| {
        store.read_with(cx, |store, _| store.session_file(id).map(str::to_owned))
    };
    // The fork has none.
    let first = session(cx);
    let messages = block_on(harness.api.fork_messages(id)).unwrap();
    block_on(harness.api.fork(id, &messages.last().unwrap().entry_id)).unwrap();
    wait(cx, |cx| session(cx) != first && !shows(cx, "#7"));
    settle(cx);
    assert!(shows(cx, "Go to Modified data/words.ts"));

    // The clone has those of the session it is a copy of.
    store.update(cx, |store, cx| store.open_pr(8, cx));
    wait(cx, |cx| shows(cx, "Merged") && !shows(cx, "Loading"));
    let fork = session(cx);
    block_on(harness.api.clone_session(id)).unwrap();
    wait(cx, |cx| session(cx) != fork && shows(cx, "Merged"));
    settle(cx);
    assert!(shows(cx, "Go to Added LICENSE") || shows(cx, "Added LICENSE"));
    assert_eq!(shown(&store, cx), Tab::Pr(8));
}
