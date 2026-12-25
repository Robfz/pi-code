//! Going back to a conversation: it is as it was left, and catches up.

use std::fs;
use std::sync::Arc;

use futures_lite::future::block_on;
use gpui_kit::{ListOffset, px};
use pi_code_client::protocol::Entry;
use serde_json::json;

use super::proxy::Proxy;
use super::recording::Recording;
use super::*;
use crate::store::RECENT;

/// Whether the open conversation caught up and is what the server has.
fn is_up_to_date(store: &Entity<Store>, cx: &mut VisualTestContext, harness: &Harness) -> bool {
    let id = store.read_with(cx, |store, _| store.conversation.as_ref().unwrap().agent_id.clone());
    let server = harness.snapshot(&id);
    store.read_with(cx, |store, _| {
        let session = store.session().expect("shown all along");
        let ids = |entries: &[Arc<Entry>]| entries.iter().map(|entry| entry.id.clone()).collect::<Vec<_>>();
        !store.is_behind()
            && session.seq == server.seq
            && ids(&session.transcript.entries) == ids(&server.transcript.entries)
            && serde_json::to_value(&session.live).unwrap() == serde_json::to_value(&server.live).unwrap()
    })
}

/// Opens a conversation that was left, without waiting for the server.
fn go_back(store: &Entity<Store>, cx: &mut VisualTestContext, id: &str) {
    store.update(cx, |store, cx| {
        store.select(id.to_owned(), cx);
        assert!(store.session().is_some() && store.is_behind());
    });
}

#[gpui::test]
fn a_conversation_left_is_shown_at_once_and_catches_up(cx: &mut TestAppContext) {
    let harness = Harness::start(&["tool-storm", "history"]);
    let proxy = Proxy::new(&harness);
    let [first, second] = [0, 1].map(|ix| harness.conversations[ix].id());
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    select(&store, cx, first);
    type_text(cx, "later");
    select(&store, cx, second);

    // Its run passes out of sight.
    send_prompt(&store, cx, first);
    harness.wait_for(first, |s| !s.agent.is_streaming && !s.transcript.entries.is_empty());
    // Until it caught up, a message might steer a run that is over.
    proxy.hold_streams(true);
    go_back(&store, cx, first);
    press(cx, "enter");
    proxy.hold_streams(false);
    wait(cx, |cx| is_up_to_date(&store, cx, &harness));
    assert_eq!(draft_text(&store, cx), "later");
    assert_eq!(proxy.commands().len(), 1, "only the prompt");

    // Where it was read, and what was expanded.
    let key = store.update(cx, |store, cx| {
        let conversation = store.conversation.as_ref().unwrap();
        let is_work = |row: &&Row| matches!(row.kind, RowKind::Worked { .. });
        let key = rows(conversation).find(is_work).unwrap().key.clone();
        store.set_open(&key, key.clone(), true, cx);
        let list = &store.conversation.as_ref().unwrap().list;
        list.scroll_to(ListOffset { item_ix: 4, offset_in_item: px(3.) });
        key
    });
    let place = |store: &Store| {
        let conversation = store.conversation.as_ref().unwrap();
        let top = conversation.list.logical_scroll_top();
        (top.item_ix, top.offset_in_item, conversation.is_open(&key, false))
    };
    wait(cx, |_| true);
    let left = store.read_with(cx, |store, _| place(store));
    assert!(left.2);
    go_back(&store, cx, second);
    wait(cx, |cx| is_up_to_date(&store, cx, &harness));
    go_back(&store, cx, first);
    wait(cx, |cx| is_up_to_date(&store, cx, &harness));
    assert_eq!(store.read_with(cx, |store, _| place(store)), left);
    assert_eq!(proxy.snapshots(), 2, "one per conversation");
}

#[gpui::test]
fn what_the_server_cannot_replay_is_fetched_behind_the_old_content(cx: &mut TestAppContext) {
    let harness = Harness::start(&["history", "history"]);
    let proxy = Proxy::new(&harness);
    let [first, second] = [0, 1].map(|ix| harness.conversations[ix].id());
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    select(&store, cx, first);
    // No log goes back, or forward, to this.
    store.update(cx, |store, _| {
        store.conversation.as_mut().unwrap().session.as_mut().unwrap().seq = 1_000_000;
    });
    select(&store, cx, second);
    go_back(&store, cx, first);
    wait(cx, |cx| is_up_to_date(&store, cx, &harness));
    assert_eq!(proxy.snapshots(), 3);
}

#[gpui::test]
fn an_agent_restarted_meanwhile_is_fetched_again(cx: &mut TestAppContext) {
    let harness = Harness::start(&["history"]);
    let projects = harness.conversations[0].cwd.rsplit_once('/').unwrap().0;
    let cwd = format!("{projects}/broken");
    fs::create_dir_all(&cwd).unwrap();
    // Without a fixture for the folder, pi exits.
    let agent = block_on(harness.api.open_agent(&cwd)).unwrap().id;
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, &agent);
    let status = |store: &Store| store.session().unwrap().agent.status.clone();
    run_until(&store, cx, |store| status(store) == "exited");
    select(&store, cx, harness.conversations[0].id());

    let fixture = format!("{}/dev/composer.jsonl", env!("CARGO_MANIFEST_DIR"));
    let control = json!({ "fixture": fixture, "speed": 0 }).to_string();
    fs::write(format!("{projects}/../../control/broken.json"), control).unwrap();
    block_on(harness.api.restart_agent(&agent)).unwrap();
    harness.wait_for(&agent, |s| s.agent.status == "ready");
    go_back(&store, cx, &agent);
    wait(cx, |cx| is_up_to_date(&store, cx, &harness));
    assert_eq!(store.read_with(cx, |store, _| status(store)), "ready");
}

#[gpui::test]
fn nothing_is_kept_of_a_closed_conversation(cx: &mut TestAppContext) {
    let harness = Harness::start(&["history", "history"]);
    let [first, second] = [0, 1].map(|ix| harness.conversations[ix].id());
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, first);
    select(&store, cx, second);
    block_on(harness.api.close_agent(first)).unwrap();
    run_until(&store, cx, |store| !store.agents.contains_key(first));
    store.update(cx, |store, cx| {
        store.select(first.to_owned(), cx);
        assert!(store.session().is_none());
    });
}

#[gpui::test]
fn a_snapshot_of_the_conversation_just_left_changes_nothing(cx: &mut TestAppContext) {
    let harness = Harness::start(&["history", "history"]);
    let proxy = Proxy::new(&harness);
    let [first, second] = [0, 1].map(|ix| harness.conversations[ix].id());
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    select(&store, cx, first);
    proxy.garble_snapshots(true);
    store.update(cx, |store, cx| store.select(second.to_owned(), cx));
    // Left before it is asked for, it never is.
    let start = Instant::now();
    while proxy.snapshots() < 2 {
        assert!(start.elapsed() < TIMEOUT, "timed out");
        thread::sleep(Duration::from_millis(1));
    }
    go_back(&store, cx, first);
    wait(cx, |cx| is_up_to_date(&store, cx, &harness));
    let start = Instant::now();
    run_until(&store, cx, |_| start.elapsed() > Duration::from_millis(300));
    store.read_with(cx, |store, _| {
        assert!(store.is_open(first) && store.conversation.as_ref().unwrap().error.is_none());
    });
}

#[gpui::test]
fn the_ones_left_longest_ago_are_dropped(cx: &mut TestAppContext) {
    let session = Recording::session(&[("user", "Hi".into()), ("assistant", "Hello".into())]);
    let harness = Harness::start(&[session.path(); RECENT + 2]);
    let (store, cx) = open_window(&harness, cx);
    for conversation in &harness.conversations {
        select(&store, cx, conversation.id());
    }
    go_back(&store, cx, harness.conversations[1].id());
    store.update(cx, |store, cx| {
        store.select(harness.conversations[0].id().to_owned(), cx);
        assert!(store.session().is_none(), "the first was dropped");
    });
}
