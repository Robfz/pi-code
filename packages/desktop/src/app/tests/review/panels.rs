//! The room that the pane and the conversation have, and what goes from one to the other.

use futures_lite::future::block_on;
use gpui_kit::{ListOffset, ListState};

use pi_code_client::api::DialogAnswer;

use super::*;
use crate::app::tests::dialogs::dialog;
use crate::app::tests::recording::Recording;
use crate::views::renders::{REVIEW, TRANSCRIPT};

fn is_open(store: &Entity<Store>, cx: &mut VisualTestContext) -> bool {
    store.read_with(cx, |store, cx| {
        let agent = &store.conversation.as_ref().unwrap().agent_id;
        store.review.read(cx).of(agent).pane_open
    })
}

/// The width of the pane, or None while it isn't shown, and whether the composer is.
fn shown(cx: &mut VisualTestContext) -> (Option<f32>, bool) {
    draw(cx);
    let pane = cx.update(|window, _| window.try_find("review-pane").map(|pane| pane.bounds().size.width));
    (pane.map(f32::from), shows(cx, "Message"))
}

#[gpui::test]
fn the_pane_shares_the_room_with_the_conversation(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let (store, cx) = open_window(&harness, cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    select(&store, cx, harness.conversations[0].id());
    wait(cx, |cx| shows(cx, "Review, uncommitted changes"));
    assert_eq!(shown(cx), (None, true));

    // Opened with its button, it leaves the focus in the composer.
    cx.update(|window, cx| window.click("review-toggle", cx));
    settle(cx);
    assert_eq!(shown(cx), (Some(460.), true));
    let conversation = place_of(cx, "Message");
    assert!(conversation.right() < px(740.) && conversation.left() > px(280.), "{conversation:?}");
    type_text(cx, "typed");
    assert_eq!(draft_text(&store, cx), "typed");
    // The header counts what the pane lists.
    wait(cx, |cx| shows(cx, "Review, 9 changed files"));

    // A tab takes the focus, and gives it back when the pane goes.
    click_label(cx, "Files");
    click_label(cx, "Close pane");
    assert_eq!(shown(cx), (None, true));
    assert!(shows(cx, "Review, uncommitted changes"), "what is known may be old");
    type_text(cx, " more");
    assert_eq!(draft_text(&store, cx), "typed more");
}

#[gpui::test]
fn in_a_narrow_window_the_pane_is_in_the_conversations_place(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let (store, cx) = open_review(&harness, Tab::Changes, cx);
    cx.simulate_resize(size(px(1023.), px(800.)));
    assert_eq!(shown(cx), (Some(743.), false));
    cx.simulate_resize(size(px(1024.), px(800.)));
    assert_eq!(shown(cx), (Some(372.), true));
    cx.simulate_resize(size(px(800.), px(600.)));
    click_label(cx, "Close pane");
    assert_eq!((shown(cx), is_open(&store, cx)), ((None, true), false));

    // So does a reference, which leads to the composer.
    open_pane(&store, cx, Tab::Changes);
    go_to(cx, "Modified data/words.ts");
    pick(cx, "data/words.ts", Side::New, 8, 8);
    assert_eq!((shown(cx), is_open(&store, cx)), ((None, true), false));
    type_text(cx, "why?");
    assert_eq!(draft_text(&store, cx), "@data/words.ts:8 why?");
}

#[gpui::test]
fn a_question_comes_in_front_of_the_pane_in_a_narrow_window(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review:extension-dialog"]);
    let conversation = &harness.conversations[0];
    let (store, cx) = open_review(&harness, Tab::Changes, cx);
    cx.simulate_resize(size(px(800.), px(600.)));
    drop(harness.api.prompt(conversation.id(), conversation.prompt(), &[], None));
    dialog(cx, "S0 pick a fruit");
    assert!(!is_open(&store, cx));

    // What it is about can be looked at before it is answered.
    cx.update(|window, cx| window.click("review-toggle", cx));
    settle(cx);
    assert_eq!(shown(cx).0, Some(520.));
    click_label(cx, "Close pane");
    dialog(cx, "S0 pick a fruit");

    // With room for both, it stays where it is.
    cx.simulate_resize(size(px(1200.), px(800.)));
    open_pane(&store, cx, Tab::Changes);
    dialog(cx, "S0 pick a fruit");
    assert!(is_open(&store, cx));
    cx.simulate_resize(size(px(800.), px(600.)));
    cx.run_until_parked();
    assert!(!is_open(&store, cx), "it would be hidden");
}

#[gpui::test]
fn each_question_comes_in_front_of_the_pane_in_a_narrow_window(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review:dev/dialogs.jsonl"]);
    let conversation = &harness.conversations[0];
    let (store, cx) = open_review(&harness, Tab::Changes, cx);
    cx.simulate_resize(size(px(800.), px(600.)));
    drop(harness.api.prompt(conversation.id(), conversation.prompt(), &[], None));
    let waiting = harness.wait_for(conversation.id(), |s| s.live.dialogs.len() == 4).live.dialogs;
    dialog(cx, "Which environment?");
    open_pane(&store, cx, Tab::Changes);
    // The one that is looked into is answered elsewhere, and the next one comes up.
    let answer =
        harness.api.answer_dialog(conversation.id(), waiting[0].id().unwrap(), DialogAnswer::Cancelled);
    block_on(answer).unwrap();
    dialog(cx, "Run the migrations?");
    assert!(!is_open(&store, cx));
}

#[gpui::test]
fn neither_typing_nor_a_streamed_word_renders_the_pane(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review:long-stream@20"]);
    let proxy = Proxy::new(&harness);
    let id = harness.conversations[0].id();
    harness.wait_for(id, |s| s.git_status.status().is_some());
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    select(&store, cx, id);
    open_pane(&store, cx, Tab::Changes);
    proxy.stall_after(Some("\"text_delta\""));
    send_prompt(&store, cx, id);
    let seq = |store: &Store| store.session().unwrap().seq;
    let next_word = |cx: &mut VisualTestContext| {
        let shown = store.read_with(cx, |store, _| seq(store));
        proxy.let_through();
        run_until(&store, cx, |store| seq(store) > shown);
    };
    run_until(&store, cx, |store| store.session().unwrap().live.streaming.is_some());
    // The first key after the pointer moved draws the whole window, to hide the pointer.
    cx.simulate_input("It ");
    draw(cx);
    // So does a text that comes into the transcript, once: a selection goes through the texts of the window in
    // the order they are painted, which the kit learns from a frame that paints them all.
    let before = REVIEW.get();
    next_word(cx);
    assert!(REVIEW.get() - before <= 1, "the text may have been there before its first word was awaited");
    let before = (REVIEW.get(), TRANSCRIPT.get());
    for _ in 0..10 {
        next_word(cx);
    }
    cx.simulate_input("is typed");
    assert_eq!(draft_text(&store, cx), "It is typed");
    assert_eq!(REVIEW.get(), before.0);
    assert!(TRANSCRIPT.get() >= before.1 + 10);
}

#[gpui::test]
fn a_selection_of_text_stays_on_its_side(cx: &mut TestAppContext) {
    let recording = Recording::session(&[("user", "Go".to_owned()), ("assistant", "An answer".to_owned())]);
    let harness = Harness::start(&[&format!("review:{}", recording.path())]);
    let (store, cx) = open_review(&harness, Tab::Changes, cx);
    go_to(cx, "Added src/notes.ts");
    let line = |cx: &mut VisualTestContext, line| {
        draw(cx);
        testing::text("src/notes.ts", Side::New, line).unwrap()
    };
    let (first, second) = (line(cx, 1), line(cx, 2));
    let answer = bounds(&store, cx, 1).center();
    let selected = drag(cx, first, answer);
    assert!(!selected.contains("answer"), "{selected}");
    let selected = drag(cx, answer, second);
    assert!(!selected.contains("note1"), "{selected}");
    assert_eq!(drag(cx, first, second), "export const note1 = 1;\n");
    assert_eq!(draft_text(&store, cx), "", "no line was picked");
}

/// A conversation long enough to scroll, without anything parsed in the background.
fn long_session() -> Recording {
    let text = "Some words that wrap over the lines of the column the transcript has. ".repeat(8);
    let messages = (0..60).map(|ix| match ix % 2 {
        0 => ("user", format!("Question {ix}. {text}")),
        _ => ("assistant", format!("Answer {ix}. {text}")),
    });
    Recording::session(&messages.collect::<Vec<_>>())
}

fn transcript(store: &Entity<Store>, cx: &mut VisualTestContext) -> ListState {
    store.read_with(cx, |store, _| store.conversation.as_ref().unwrap().list.clone())
}

#[gpui::test]
fn the_transcript_keeps_its_place_when_the_pane_comes_and_goes(cx: &mut TestAppContext) {
    let recording = long_session();
    let harness = Harness::start(&[&format!("review:{}", recording.path())]);
    let (store, cx) = open_window(&harness, cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    let id = harness.conversations[0].id();
    select(&store, cx, id);
    draw(cx);
    let list = transcript(&store, cx);
    let toggle = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| window.click("review-toggle", cx));
        cx.run_until_parked();
        draw(cx);
    };

    // At the end, it stays there.
    let is_at_end = || {
        let last = list.bounds_for_item(list.item_count() - 1).map(|row| row.bottom());
        list.is_following_tail() && last.is_some_and(|bottom| bottom <= list.viewport_bounds().bottom())
    };
    assert!(is_at_end());
    toggle(cx);
    assert!(is_at_end());
    toggle(cx);
    assert!(is_at_end());

    // Halfway through a row, it stays halfway through it.
    let row = store.read_with(cx, |store, _| {
        let rows = rows(store.conversation.as_ref().unwrap());
        rows.enumerate().filter(|(_, row)| is_text(row)).nth(10).unwrap().0
    });
    let height = |list: &ListState| list.bounds_for_item(row).unwrap().size.height;
    list.scroll_to(ListOffset { item_ix: row, offset_in_item: px(0.) });
    draw(cx);
    let wide = height(&list);
    list.scroll_to(ListOffset { item_ix: row, offset_in_item: wide / 2. });
    store.update(cx, |_, cx| cx.notify());
    draw(cx);
    let halfway = |list: &ListState| {
        let place = list.logical_scroll_top();
        assert_eq!(place.item_ix, row);
        assert!((place.offset_in_item - height(list) / 2.).abs() <= px(1.), "{place:?} {}", height(list));
    };
    halfway(&list);
    toggle(cx);
    assert!(height(&list) > wide);
    halfway(&list);
    toggle(cx);
    assert_eq!(height(&list), wide);
    halfway(&list);
}

#[gpui::test]
fn the_pane_and_its_tab_belong_to_the_conversation(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review", "history"]);
    let (store, cx) = open_review(&harness, Tab::Files, cx);
    select(&store, cx, harness.conversations[1].id());
    assert_eq!(shown(cx).0, None);
    open_pane(&store, cx, Tab::Changes);
    wait(cx, |cx| shows(cx, "No changes"));
    select(&store, cx, harness.conversations[0].id());
    draw(cx);
    assert!(shows(cx, "Close pane") && !shows(cx, "No changes"));
}

/// Waits until three seconds go by without anything that moves in the window or draws the pane. The server can
/// have something to say meanwhile, and the caret blinks for a while.
#[track_caller]
fn wait_still(cx: &mut VisualTestContext) {
    let start = Instant::now();
    let is_still = |cx: &mut VisualTestContext| {
        let before = REVIEW.get();
        let mut moves = 0;
        for _ in 0..30 {
            cx.executor().advance_clock(Duration::from_millis(100));
            cx.run_until_parked();
            moves += cx.update(|window, cx| window.simulate_next_frame(cx));
        }
        moves == 0 && REVIEW.get() == before
    };
    while !is_still(cx) {
        assert!(start.elapsed() < TIMEOUT, "something moves");
        thread::sleep(Duration::from_millis(5));
    }
}

#[gpui::test]
fn nothing_draws_the_pane_while_it_waits_or_is_left_alone(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let proxy = Proxy::new(&harness);
    let id = harness.conversations[0].id();
    harness.wait_for(id, |s| s.git_status.status().is_some());
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    select(&store, cx, id);
    open_pane(&store, cx, Tab::Changes);
    wait_still(cx);

    // While each request is on its way, and once it was answered.
    let is_off = |cx: &mut VisualTestContext, button: &'static str| {
        cx.update(|window, _| window.find(button).disabled() == Some(true))
    };
    let hold = |cx: &mut VisualTestContext, request, act: &dyn Fn(&mut VisualTestContext), button| {
        proxy.hold(Some(request));
        let before = proxy.requests(request).len();
        act(cx);
        wait(cx, |_| proxy.requests(request).len() > before);
        assert!(is_off(cx, button), "{button}");
        wait_still(cx);
        assert!(is_off(cx, button), "{button}");
        proxy.hold(None);
        settle(cx);
        wait(cx, |cx| cx.update(|window, _| window.try_find(button).is_none()) || !is_off(cx, button));
        wait_still(cx);
    };
    let click = |button: &'static str| {
        move |cx: &mut VisualTestContext| cx.update(|window, cx| window.click(button, cx))
    };
    hold(cx, "/git/diff", &click("refresh-review"), "refresh-review");
    click_label(cx, "Branch");
    settle(cx);
    hold(cx, "/git/fetch", &click("fetch-origin"), "fetch-origin");
    let open_pr = |cx: &mut VisualTestContext| store.update(cx, |store, cx| store.open_pr(7, cx));
    hold(cx, "\"number\":7", &open_pr, "refresh-review");
    harness.conversations[0].push_to_pr(7);
    block_on(harness.api.poll_prs(id)).unwrap();
    wait(cx, |cx| shows(cx, "Outdated"));
    hold(cx, "/refresh", &click("refresh-pr"), "refresh-pr");
}

#[gpui::test]
fn a_tab_that_is_shown_again_is_read_again_only_if_it_is_stale(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let proxy = Proxy::new(&harness);
    let id = harness.conversations[0].id();
    harness.wait_for(id, |s| s.git_status.status().is_some());
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    select(&store, cx, id);
    open_pane(&store, cx, Tab::Changes);
    let diffs = || proxy.requests("/git/diff").len();
    // The server can have something to say meanwhile.
    wait(cx, |cx| {
        let before = diffs();
        for tab in ["Files", "Changes", "Files", "Changes"] {
            click_label(cx, tab);
        }
        settle(cx);
        diffs() == before
    });
}

#[gpui::test]
fn the_refresh_button_is_off_only_for_what_it_asked_for(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let proxy = Proxy::new(&harness);
    let id = harness.conversations[0].id();
    harness.wait_for(id, |s| s.git_status.status().is_some());
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    select(&store, cx, id);
    open_pane(&store, cx, Tab::Changes);
    let is_off = |cx: &mut VisualTestContext| {
        draw(cx);
        cx.update(|window, _| window.find("refresh-review").disabled() == Some(true))
    };
    let diffs = || proxy.requests("/git/diff").len();
    let before = diffs();
    proxy.hold(Some("/git/diff"));
    send_prompt(&store, cx, id);
    wait(cx, |_| diffs() > before);
    assert!(READING.get() && !is_off(cx));
    cx.update(|window, cx| window.click("refresh-review", cx));
    assert!(is_off(cx));
    proxy.hold(None);
    settle(cx);
    assert!(!is_off(cx));
}

#[gpui::test]
fn its_keys_open_and_close_the_pane(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let id = harness.conversations[0].id();
    harness.wait_for(id, |s| s.git_status.status().is_some());
    let (store, cx) = open_window(&harness, cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    press(cx, "cmd-r");
    select(&store, cx, id);
    draw(cx);
    assert!(!shows(cx, "Close pane"), "there was no conversation to review");

    // The focus stays in the composer.
    press(cx, "cmd-r");
    settle(cx);
    type_text(cx, "a");
    press(cx, "cmd-k r");
    assert!(!shows(cx, "Close pane"));
    type_text(cx, "b");
    assert_eq!(draft_text(&store, cx), "ab");

    // From the pane it goes back there.
    press(cx, "cmd-r");
    settle(cx);
    click_label(cx, "Files");
    settle(cx);
    type_text(cx, "util");
    assert_eq!(draft_text(&store, cx), "ab");
    press(cx, "cmd-r");
    assert!(!shows(cx, "Close pane"));
    type_text(cx, "c");
    assert_eq!(draft_text(&store, cx), "abc");
}
