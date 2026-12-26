//! The window against a real server with fake pi.

use std::cell::Cell;
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use gpui_kit::base::{Root, TextSelection};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    AppContext as _, Bounds, Entity, EventEmitter, Pixels, Point, TestAppContext, VisualTestContext,
};
use pi_code_client::api::Api;
use pi_code_client::turns::{Step, StepKind};

use super::PiCode;
use crate::conversation::Conversation;
use crate::place::Place;
use crate::rows::{Row, RowKind};
use crate::store::{Connection, Store};
use harness::Harness;
use proxy::Proxy;

#[path = "../../tests/harness/mod.rs"]
mod harness;
mod proxy;
mod recording;

mod builtin_tools;
mod closed;
mod composer;
mod delete;
mod dialogs;
mod flows;
mod held_keys;
mod images;
mod keyboard;
mod leaving;
mod live_output;
mod messages;
mod navigation;
mod palette;
mod picker;
mod place;
mod recent;
mod review;
mod review_opening;
mod selection;
mod session;
mod sessions;
mod settings;
mod sidebar;
mod starting;
mod subagents;
mod transcript;
mod tree;
mod turns;
mod worktrees;

/// Only to not hang: the machines of CI are several times slower than a developer's.
const TIMEOUT: Duration = Duration::from_secs(120);

fn open_window<'a>(
    harness: &Harness,
    cx: &'a mut TestAppContext,
) -> (Entity<Store>, &'a mut VisualTestContext) {
    open_window_on(harness.api.clone(), cx)
}

fn open_window_on(api: Api, cx: &mut TestAppContext) -> (Entity<Store>, &mut VisualTestContext) {
    // Updates come from the client's threads, which the test scheduler doesn't know.
    cx.executor().allow_parking();
    cx.update(super::init);
    let place = cx.update(|cx| Place::read(api.base(), cx));
    let mut store = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let app = cx.new(|cx| PiCode::new(api, None, place, window, cx));
        store = Some(app.read(cx).store.clone());
        Root::new(app, window, cx)
    });
    (store.expect("the window is built"), cx)
}

/// Runs the app until the store is as `expected`.
#[track_caller]
fn run_until(store: &Entity<Store>, cx: &mut VisualTestContext, expected: impl Fn(&Store) -> bool) {
    let start = Instant::now();
    loop {
        cx.run_until_parked();
        if store.read_with(cx, |store, _| expected(store)) {
            return;
        }
        assert!(start.elapsed() < TIMEOUT, "timed out");
        thread::sleep(Duration::from_millis(5));
        cx.executor().advance_clock(Duration::from_millis(16));
    }
}

/// Draws the window until `done`.
#[track_caller]
fn wait(cx: &mut VisualTestContext, mut done: impl FnMut(&mut VisualTestContext) -> bool) {
    let start = Instant::now();
    loop {
        cx.run_until_parked();
        cx.update(|window, cx| window.render_frame(cx));
        if done(cx) {
            return;
        }
        assert!(start.elapsed() < TIMEOUT, "timed out");
        thread::sleep(Duration::from_millis(5));
        cx.executor().advance_clock(Duration::from_millis(16));
    }
}

/// Whether nothing in the window moves, once what opened, closed or scrolled has. Some of that goes by the time of
/// the machine.
fn comes_to_rest(cx: &mut VisualTestContext) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        cx.executor().advance_clock(Duration::from_millis(500));
        cx.run_until_parked();
        let moving = cx.update(|window, cx| {
            window.render_frame(cx);
            window.simulate_next_frame(cx)
        });
        if moving == 0 {
            return true;
        }
        thread::sleep(Duration::from_millis(20));
    }
    false
}

/// Presses keys, one after the other.
fn press(cx: &mut VisualTestContext, keys: &str) {
    for key in keys.split(' ') {
        cx.update(|window, cx| window.press(key, cx));
        cx.run_until_parked();
    }
}

fn type_text(cx: &mut VisualTestContext, text: &str) {
    cx.update(|window, cx| window.input(text, cx));
    cx.run_until_parked();
}

/// Whether an element with the accessible name is on screen.
fn shows(cx: &mut VisualTestContext, label: &str) -> bool {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.find_all_by_label(label).iter().any(|element| element.visible())
    })
}

/// What is selected by dragging the pointer from one place to another.
fn drag(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) -> String {
    cx.update(|window, cx| {
        window.drag(from, to, cx);
        window.render_frame(cx);
        TextSelection::selected_text(window, cx)
    })
}

/// Where the row at `ix` is in the window.
#[track_caller]
fn bounds(store: &Entity<Store>, cx: &mut VisualTestContext, ix: usize) -> Bounds<Pixels> {
    store.read_with(cx, |store, _| {
        store.conversation.as_ref().unwrap().list.bounds_for_item(ix).expect("the row is in sight")
    })
}

/// The text of the open conversation's draft.
fn draft_text(store: &Entity<Store>, cx: &mut VisualTestContext) -> String {
    store.read_with(cx, |store, cx| {
        let agent = &store.conversation.as_ref().unwrap().agent_id;
        store.drafts.read(cx).get(agent).map(|draft| draft.text.clone()).unwrap_or_default()
    })
}

/// The rows of the open conversation.
fn rows(conversation: &Conversation) -> impl DoubleEndedIterator<Item = &Row> {
    (0..conversation.list.item_count()).map(|ix| &**conversation.row(ix).expect("a row per item"))
}

fn is_text(row: &&Row) -> bool {
    matches!(&row.kind, RowKind::Step(Step { kind: StepKind::Text { .. }, .. }))
}

fn is_running(store: &Store) -> bool {
    store.session().is_some_and(|session| session.live.run.active)
}

fn select(store: &Entity<Store>, cx: &mut VisualTestContext, id: &str) {
    store.update(cx, |store, cx| store.select(id.to_owned(), cx));
    run_until(store, cx, |store| store.session().is_some());
}

fn send_prompt(store: &Entity<Store>, cx: &mut VisualTestContext, id: &str) {
    drop(store.read_with(cx, |store, _| store.api.prompt(id, "Go", &[], None)));
}

/// The agent on screen.
fn open_id(store: &Store) -> Option<&str> {
    store.conversation.as_ref().map(|conversation| conversation.agent_id.as_str())
}

/// Opens the window once the server's lists are there.
fn open_listed(api: Api, cx: &mut TestAppContext) -> (Entity<Store>, &mut VisualTestContext) {
    let (store, cx) = open_window_on(api, cx);
    run_until(&store, cx, |store| store.connection == Connection::Live);
    (store, cx)
}

/// How often the store told of what the event `E` is about, from here on.
fn count_events<E: 'static>(store: &Entity<Store>, cx: &mut VisualTestContext) -> Rc<Cell<usize>>
where
    Store: EventEmitter<E>,
{
    let count = Rc::new(Cell::new(0));
    let counted = count.clone();
    cx.update(|_, cx| {
        cx.subscribe(store, move |_, _: &E, _| counted.set(counted.get() + 1)).detach();
    });
    count
}

fn attention<'a>(store: &'a Store, id: &str) -> &'a str {
    store.agents.get(id).map_or("", |agent| agent.attention.as_str())
}

#[gpui::test]
fn the_conversation_on_screen_is_acked(cx: &mut TestAppContext) {
    let harness = Harness::start(&["short-answer", "short-answer", "short-answer"]);
    let [first, second, third] = [0, 1, 2].map(|i| harness.conversations[i].id());
    let (store, cx) = open_window(&harness, cx);
    cx.update(|window, _| window.activate_window());
    select(&store, cx, second);

    // Off screen: kept until it is opened.
    send_prompt(&store, cx, first);
    run_until(&store, cx, |store| attention(store, first) == "finished");
    select(&store, cx, first);
    run_until(&store, cx, |store| attention(store, first) == "none");

    // On screen in the active window: acked as soon as it is raised.
    select(&store, cx, second);
    send_prompt(&store, cx, second);
    run_until(&store, cx, |_| {
        let snapshot = harness.snapshot(second);
        !snapshot.transcript.entries.is_empty()
            && !snapshot.agent.is_streaming
            && snapshot.agent.attention == "none"
    });

    // On screen in an inactive window: kept until the window is active again.
    select(&store, cx, third);
    cx.deactivate_window();
    send_prompt(&store, cx, third);
    run_until(&store, cx, |store| attention(store, third) == "finished");
    thread::sleep(Duration::from_millis(200));
    assert_eq!(harness.snapshot(third).agent.attention, "finished");
    cx.update(|window, _| window.activate_window());
    run_until(&store, cx, |store| attention(store, third) == "none");
}

#[gpui::test]
fn a_streamed_block_keeps_its_view_when_committed(cx: &mut TestAppContext) {
    let harness = Harness::start(&["short-answer@10"]);
    let proxy = Proxy::new(&harness);
    let id = harness.conversations[0].id();
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    select(&store, cx, id);
    proxy.stall_after(Some("\"text_delta\""));
    send_prompt(&store, cx, id);

    let answer = |store: &Store| {
        let conversation = store.conversation.as_ref()?;
        Some(conversation.view(&rows(conversation).rfind(is_text)?.key)?.state().entity_id())
    };
    run_until(&store, cx, |store| answer(store).is_some());
    let streaming = store.read_with(cx, |store, _| {
        assert!(store.session().unwrap().live.streaming.is_some());
        answer(store)
    });

    // The message has ended, and its entry is still to come.
    proxy.stall_after(Some("\"message_end\""));
    let start = Instant::now();
    run_until(&store, cx, |store| {
        assert_eq!(answer(store), streaming);
        proxy.is_stalled() && start.elapsed() > Duration::from_millis(300)
    });
    proxy.stall_after(None);
    run_until(&store, cx, |store| !is_running(store));
    store.read_with(cx, |store, _| {
        assert!(store.session().unwrap().live.streaming.is_none());
        assert_eq!(answer(store), streaming);
        let conversation = store.conversation.as_ref().unwrap();
        assert_eq!(rows(conversation).count(), conversation.list.item_count());
    });
}
