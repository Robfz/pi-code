//! What the transcript shows, where it stays while it is read, and what is rendered when.

use gpui_kit::{App, FollowMode, ListOffset, ListState, ScrollDelta, ScrollEvent, Window, point, px, size};

use super::proxy::Proxy;
use super::recording::Recording;
use super::*;
use crate::views::renders::{HEADER, SIDEBAR, TRANSCRIPT};

/// An event with more of an answer's text.
const WORD: &str = "\"text_delta\"";

/// What is shown of the last text.
fn last_text(store: &Entity<Store>, cx: &mut VisualTestContext) -> Option<String> {
    store.read_with(cx, |store, cx| {
        let conversation = store.conversation.as_ref()?;
        let row = rows(conversation).rfind(is_text)?;
        Some(conversation.view(&row.key)?.state().read(cx).rendered_text().as_str().to_owned())
    })
}

#[gpui::test]
fn the_end_of_an_answer_that_arrives_with_its_commit_is_shown(cx: &mut TestAppContext) {
    let harness = Harness::start(&["long-stream@20"]);
    let proxy = Proxy::new(&harness);
    let id = harness.conversations[0].id();
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    select(&store, cx, id);
    proxy.stall_after(Some(WORD));
    send_prompt(&store, cx, id);
    wait(cx, |cx| {
        proxy.let_through();
        last_text(&store, cx).is_some_and(|text| text.contains("Server entry point"))
    });
    assert!(!last_text(&store, cx).unwrap().contains("The change"));
    // The rest is one batch.
    proxy.stall_after(None);
    harness.wait_for(id, |s| !s.agent.is_streaming);
    run_until(&store, cx, |store| !is_running(store));
    let stats = store
        .read_with(cx, |store, _| store.conversation.as_ref().unwrap().turns().last().unwrap().stats(""));
    let text = stats.final_text.as_ref().unwrap();
    let last_words = text.trim_end().rsplit('\n').next().unwrap();
    let shown = last_text(&store, cx).unwrap();
    assert!(shown.trim_end().ends_with(last_words), "{shown}");
}

/// Texts of over 10 KB between short ones.
fn long_session() -> Recording {
    let paragraph = "A paragraph that wraps over a few lines of the column the transcript has. ".repeat(6);
    let long = format!("## Title\n\n{paragraph}\n\n```ts\nconst a = 1;\nconst b = 2;\n```\n\n").repeat(24);
    let messages = (0..40).map(|ix| match ix % 2 {
        0 => ("user", format!("Question {ix}")),
        _ => ("assistant", format!("Answer {ix}\n\n{long}")),
    });
    Recording::session(&messages.collect::<Vec<_>>())
}

/// The first row whose top is in sight, and where that is.
pub fn row_in_sight(store: &Entity<Store>, cx: &mut VisualTestContext) -> Option<(usize, f32)> {
    store.read_with(cx, |store, _| {
        let list = &store.conversation.as_ref().unwrap().list;
        let area = list.viewport_bounds();
        (0..list.item_count()).find_map(|ix| {
            let top = list.bounds_for_item(ix)?.top();
            (top >= area.top() && top < area.bottom()).then(|| (ix, f32::from(top)))
        })
    })
}

fn heights(store: &Entity<Store>, cx: &mut VisualTestContext) -> Vec<Option<f32>> {
    store.read_with(cx, |store, _| {
        let list = &store.conversation.as_ref().unwrap().list;
        (0..list.item_count()).map(|ix| Some(list.bounds_for_item(ix)?.size.height.into())).collect()
    })
}

/// Scrolls the transcript up by `distance` with the wheel, or down.
pub fn scroll(window: &mut Window, cx: &mut App, distance: f32) {
    let (position, delta) = (point(px(700.), px(300.)), point(px(0.), px(distance)));
    let event = ScrollEvent { position, delta: ScrollDelta::Pixels(delta), ..Default::default() };
    window.dispatch_event(gpui_kit::PlatformInput::Scroll(event), cx);
}

/// Draws a frame, before anything in the background gets on.
pub fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.render_frame(cx));
}

#[gpui::test]
fn what_is_read_stays_in_place_while_long_texts_come_into_sight(cx: &mut TestAppContext) {
    let recording = long_session();
    let harness = Harness::start(&[recording.path()]);
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, harness.conversations[0].id());
    draw(cx);
    cx.run_until_parked();
    draw(cx);

    let mut in_sight = 0;
    for _ in 0..200 {
        // Within the area drawn ahead.
        cx.update(|window, cx| {
            scroll(window, cx, 250.);
            window.render_frame(cx);
        });
        let (reading, measured) = (row_in_sight(&store, cx), heights(&store, cx));
        cx.run_until_parked();
        draw(cx);
        if let Some((ix, top)) = reading {
            assert_eq!(row_in_sight(&store, cx), Some((ix, top)));
            in_sight += 1;
        }
        for (ix, height) in measured.iter().enumerate().filter_map(|(ix, height)| Some((ix, (*height)?))) {
            assert_eq!(heights(&store, cx)[ix], Some(height), "row {ix}");
        }
    }
    assert!(in_sight > 10, "{in_sight}");
}

/// Scrolls the row at `ix` to the top.
pub fn jump(store: &Entity<Store>, cx: &mut VisualTestContext, ix: usize) {
    store.update(cx, |store, cx| {
        let list = &store.conversation.as_ref().unwrap().list;
        list.scroll_to(ListOffset { item_ix: ix, offset_in_item: px(0.) });
        cx.notify();
    });
    draw(cx);
    cx.run_until_parked();
    draw(cx);
}

#[gpui::test]
fn a_long_text_jumped_to_gets_its_height(cx: &mut TestAppContext) {
    let recording = long_session();
    let harness = Harness::start(&[recording.path(), "history"]);
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, harness.conversations[0].id());
    draw(cx);
    let list = store.read_with(cx, |store, _| store.conversation.as_ref().unwrap().list.clone());
    // The same row first out of sight below another, then at the top.
    jump(&store, cx, 1);
    let below = list.bounds_for_item(1).unwrap().size.height;
    assert!(below > px(3000.), "{below}");
    jump(&store, cx, 39);
    jump(&store, cx, 1);
    assert_eq!(list.bounds_for_item(1).unwrap().size.height, below);
}

#[gpui::test]
fn long_texts_are_parsed_ahead_and_released_when_far(cx: &mut TestAppContext) {
    let long = "A sentence of a long answer.\n\n".repeat(200);
    let messages = (0..300).map(|ix| match ix {
        0 | 20 | 299 => ("assistant", long.clone()),
        _ => ("user", format!("Question {ix}")),
    });
    let recording = Recording::session(&messages.collect::<Vec<_>>());
    let harness = Harness::start(&[recording.path()]);
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, harness.conversations[0].id());
    let held = |cx: &mut VisualTestContext| {
        store.read_with(cx, |store, _| {
            let conversation = store.conversation.as_ref().unwrap();
            let is_held = |ix: &usize| conversation.view(&conversation.row(*ix).unwrap().key).is_some();
            (0..conversation.list.item_count()).filter(is_held).collect::<Vec<_>>()
        })
    };
    jump(&store, cx, 1);
    // The first has a footer under it.
    assert_eq!(held(cx), [0, 21], "out of sight, on both sides");
    jump(&store, cx, 301);
    assert_eq!(held(cx), [301]);
}

#[gpui::test]
fn a_streamed_answer_renders_only_the_transcript(cx: &mut TestAppContext) {
    let harness = Harness::start(&["long-stream@20", "short-answer"]);
    let proxy = Proxy::new(&harness);
    let [id, other] = [0, 1].map(|i| harness.conversations[i].id());
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    select(&store, cx, id);
    proxy.stall_after(Some(WORD));
    send_prompt(&store, cx, id);
    run_until(&store, cx, |store| {
        store.session().unwrap().live.streaming.is_some() && attention(store, id) == "none"
    });
    // What comes besides the text, such as that the agent runs, was before the first word.
    let seq = |store: &Store| store.session().unwrap().seq;
    let before = (SIDEBAR.get(), TRANSCRIPT.get());
    for _ in 0..10 {
        let shown = store.read_with(cx, |store, _| seq(store));
        proxy.let_through();
        run_until(&store, cx, |store| seq(store) > shown);
    }
    assert_eq!(SIDEBAR.get(), before.0);
    assert!(TRANSCRIPT.get() >= before.1 + 10);
    proxy.stall_after(None);
    run_until(&store, cx, |store| !is_running(store) && attention(store, id) != "none");

    // An event that changes nothing in the header. The server can have more to say meanwhile, here and
    // below, so what comes in the way of one attempt is left out.
    wait(cx, |cx| {
        let before = (HEADER.get(), TRANSCRIPT.get());
        store.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        (HEADER.get(), TRANSCRIPT.get()) == (before.0, before.1 + 1)
    });

    // Another conversation's run is the sidebar's alone.
    let start = Instant::now();
    loop {
        let before = (SIDEBAR.get(), TRANSCRIPT.get());
        let entries = harness.snapshot(other).transcript.entries.len();
        send_prompt(&store, cx, other);
        harness.wait_for(other, |s| !s.agent.is_streaming && s.transcript.entries.len() > entries);
        run_until(&store, cx, |store| attention(store, other) == "finished" && SIDEBAR.get() > before.0);
        if TRANSCRIPT.get() == before.1 {
            break;
        }
        assert!(start.elapsed() < TIMEOUT, "timed out");
    }
}

#[gpui::test]
fn the_rows_are_in_the_composers_column(cx: &mut TestAppContext) {
    let harness = Harness::start(&["tool-storm"]);
    let id = harness.conversations[0].id();
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, id);
    send_prompt(&store, cx, id);
    let is_work = |row: &&Row| matches!(row.kind, RowKind::Worked { .. });
    // The overview can tell of the end before the conversation's own events do.
    run_until(&store, cx, |store| rows(store.conversation.as_ref().unwrap()).any(|row| is_work(&row)));
    for (width, column) in [(1200., 688.), (800., 472.)] {
        cx.simulate_resize(size(px(width), px(800.)));
        draw(cx);
        let key = store.read_with(cx, |store, _| {
            rows(store.conversation.as_ref().unwrap()).find(is_work).unwrap().key.clone()
        });
        let (line, input) =
            cx.update(|window, _| (window.find(key).bounds(), window.find_by_label("Message").bounds()));
        assert_eq!(line.size.width, px(column));
        assert!(line.left() < input.left() && line.right() > input.right(), "{line:?} {input:?}");
    }
}

const JUMP: &str = "Jump to latest";
const JUMP_TO_NEWS: &str = "Jump to latest: new below";

/// Sends a prompt answered at length, and waits until the answer fills the window. No more comes then but
/// what the proxy lets through.
fn stream_past_the_window(
    store: &Entity<Store>,
    cx: &mut VisualTestContext,
    id: &str,
    proxy: &Proxy,
) -> ListState {
    select(store, cx, id);
    proxy.stall_after(Some(WORD));
    send_prompt(store, cx, id);
    let list = store.read_with(cx, |store, _| store.conversation.as_ref().unwrap().list.clone());
    wait(cx, |_| {
        proxy.let_through();
        list.max_offset_for_scrollbar().y > px(500.)
    });
    list
}

#[gpui::test]
fn a_button_leads_back_to_the_end(cx: &mut TestAppContext) {
    let harness = Harness::start(&["long-stream@20"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    let list = stream_past_the_window(&store, cx, harness.conversations[0].id(), &proxy);
    assert!(!shows(cx, JUMP) && !shows(cx, JUMP_TO_NEWS));

    cx.update(|window, cx| scroll(window, cx, 300.));
    assert!(shows(cx, JUMP));
    let place = list.logical_scroll_top();
    wait(cx, |cx| {
        proxy.let_through();
        shows(cx, JUMP_TO_NEWS)
    });
    assert_eq!(list.logical_scroll_top(), place);

    proxy.stall_after(None);
    run_until(&store, cx, |store| !is_running(store));
    draw(cx);
    let button = cx.update(|window, _| window.find("jump-to-end").bounds().center());
    // The button's changes are its own. The server can have more to say meanwhile.
    wait(cx, |cx| {
        cx.simulate_mouse_move(point(px(0.), px(0.)), None, Default::default());
        cx.run_until_parked();
        let rendered = TRANSCRIPT.get();
        cx.simulate_mouse_move(button, None, Default::default());
        cx.run_until_parked();
        TRANSCRIPT.get() == rendered
    });

    cx.simulate_click(button, Default::default());
    assert!(!shows(cx, JUMP_TO_NEWS) && list.is_following_tail());
    type_text(cx, "next");
    assert_eq!(draft_text(&store, cx), "next");
    // Nothing is new any more.
    cx.update(|window, cx| scroll(window, cx, 300.));
    assert!(shows(cx, JUMP));
}

#[gpui::test]
fn scrolling_down_close_to_the_end_follows_it_and_scrolling_up_never_does(cx: &mut TestAppContext) {
    let harness = Harness::start(&["long-stream@20"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    let list = stream_past_the_window(&store, cx, harness.conversations[0].id(), &proxy);
    cx.update(|window, cx| scroll(window, cx, 20.));
    assert!(shows(cx, JUMP));
    wait(cx, |cx| {
        proxy.let_through();
        shows(cx, JUMP_TO_NEWS)
    });

    cx.update(|window, cx| {
        list.set_follow_mode(FollowMode::Tail);
        window.render_frame(cx);
        scroll(window, cx, 300.);
        window.render_frame(cx);
        scroll(window, cx, -250.);
        window.render_frame(cx);
    });
    // Stays where it is until there is more to show.
    assert!(!list.is_following_tail() && !shows(cx, JUMP));
    wait(cx, |_| {
        proxy.let_through();
        list.is_following_tail()
    });
}

#[gpui::test]
fn the_button_goes_when_the_window_grows_to_the_end(cx: &mut TestAppContext) {
    let recording = long_session();
    let harness = Harness::start(&[recording.path()]);
    let (store, cx) = open_window(&harness, cx);
    cx.simulate_resize(size(px(1000.), px(600.)));
    select(&store, cx, harness.conversations[0].id());
    draw(cx);
    cx.run_until_parked();
    draw(cx);
    cx.update(|window, cx| scroll(window, cx, 200.));
    assert!(shows(cx, JUMP));
    cx.simulate_resize(size(px(1000.), px(900.)));
    cx.run_until_parked();
    // Without drawing again: nothing else would.
    assert!(cx.update(|window, _| window.find_all_by_label(JUMP).is_empty()));
}

#[gpui::test]
fn a_snapshot_that_cannot_be_read_can_be_asked_for_again(cx: &mut TestAppContext) {
    let harness = Harness::start(&["history", "history", "history"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    let has_focus = |cx: &mut VisualTestContext, label: &str| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            let elements = window.elements();
            elements.iter().any(|el| el.label() == Some(label) && el.focused() == Some(true))
        })
    };
    let [one, two, three] = [0, 1, 2].map(|ix| harness.conversations[ix].id().to_owned());
    let failed = |store: &Store| store.conversation.as_ref().is_some_and(|open| open.error.is_some());

    // It fails before the window was drawn with it, or after.
    for (id, is_drawn) in [(one, false), (two, true)] {
        proxy.garble_snapshots(true);
        store.update(cx, |store, cx| store.select(id, cx));
        if is_drawn {
            cx.run_until_parked();
            draw(cx);
        }
        run_until(&store, cx, failed);
        assert!(shows(cx, "Try again"));
        // Typing after it goes to the composer, unless the user went elsewhere.
        assert!(cx.update(|window, cx| window.focused(cx).is_none()), "drawn: {is_drawn}");
        proxy.garble_snapshots(false);
        cx.update(|window, cx| window.click("retry", cx));
        run_until(&store, cx, |store| store.session().is_some());
        assert!(!shows(cx, "Try again") && shows(cx, "Message"));
        assert!(has_focus(cx, "Message"), "drawn: {is_drawn}");
    }

    proxy.garble_snapshots(true);
    store.update(cx, |store, cx| store.select(three, cx));
    run_until(&store, cx, failed);
    draw(cx);
    press(cx, "tab");
    assert!(has_focus(cx, "Search"));
}
