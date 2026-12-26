//! Deleting conversations: the one that was meant, and what is on screen after that.

use std::fs;

use futures_lite::future::{block_on, poll_once};
use pi_code_client::protocol::SidebarPatch;

use super::proxy::Proxy;
use super::*;
use crate::store::DeleteTarget;

fn target(store: &Entity<Store>, cx: &mut VisualTestContext, key: &str) -> DeleteTarget {
    store.read_with(cx, |store, _| store.delete_target(store.overview().row(key).expect(key)))
}

fn is_ending(store: &Store, key: &str) -> bool {
    store.is_ending(store.overview().row(key).expect(key))
}

/// Neither a conversation nor one that was closed.
fn is_at_start(store: &Store) -> bool {
    store.conversation.is_none() && store.closed.is_none()
}

#[gpui::test]
fn one_on_screen_leaves_the_start_screen_when_the_stream_tells_first(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let proxy = Proxy::new(&harness);
    let [first, second] = [0, 1].map(|ix| &harness.conversations[ix]);
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    select(&store, cx, first.id());
    let asked = target(&store, cx, first.id());
    proxy.hold_answers(Some("DELETE"));
    let mut deleted = store.update(cx, |store, cx| store.delete(&asked, cx));
    assert!(store.read_with(cx, |store, _| is_ending(store, first.id()) && !is_ending(store, second.id())));
    run_until(&store, cx, |store| !store.agents.contains_key(first.id()));
    assert!(store.read_with(cx, |store, _| is_at_start(store)));
    // Asked again, nothing more is sent.
    drop(store.update(cx, |store, cx| store.delete(&asked, cx)));
    proxy.hold_answers(None);
    wait(cx, |_| block_on(poll_once(&mut deleted)).is_some());
    assert!(!first.has_file() && second.has_file());
    assert!(store.read_with(cx, |store, _| is_at_start(store)));
    assert_eq!(proxy.requests("DELETE").len(), 1);
}

#[gpui::test]
fn one_on_screen_leaves_the_start_screen_when_the_answer_comes_first(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let proxy = Proxy::new(&harness);
    let conversation = &harness.conversations[0];
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    select(&store, cx, conversation.id());
    proxy.stall_after(Some("\"type\":\"sidebar\""));
    block_on(harness.api.patch_sidebar(&SidebarPatch::collapse(&conversation.cwd, true))).unwrap();
    run_until(&store, cx, |_| proxy.is_stalled());
    let asked = target(&store, cx, conversation.id());
    drop(store.update(cx, |store, cx| store.delete(&asked, cx)));
    run_until(&store, cx, is_at_start);
    assert!(store.read_with(cx, |store, _| store.agents.contains_key(conversation.id())));
    proxy.stall_after(None);
    run_until(&store, cx, |store| store.agents.is_empty());
    assert!(store.read_with(cx, |store, _| is_at_start(store)));
}

#[gpui::test]
fn one_that_cannot_be_deleted_is_left_as_the_server_has_it(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let proxy = Proxy::new(&harness);
    let [first, second] = [0, 1].map(|ix| &harness.conversations[ix]);
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    select(&store, cx, first.id());
    // Refused before anything was done.
    proxy.fail(Some("DELETE"));
    let asked = target(&store, cx, first.id());
    drop(store.update(cx, |store, cx| store.delete(&asked, cx)));
    run_until(&store, cx, |store| !is_ending(store, first.id()));
    assert!(store.read_with(cx, |store, _| store.is_open(first.id()) && store.closed.is_none()));
    proxy.fail(None);

    // Its agent is stopped, but the file isn't a session that pi lists.
    fs::write(&first.session_file, "something else\n").unwrap();
    proxy.hold_answers(Some("DELETE"));
    drop(store.update(cx, |store, cx| store.delete(&asked, cx)));
    run_until(&store, cx, |store| !store.agents.contains_key(first.id()));
    assert!(store.read_with(cx, |store, _| is_at_start(store)));
    proxy.hold_answers(None);
    run_until(&store, cx, |store| store.closed.is_some());
    assert!(first.has_file());

    // The same for one that the user has left by then.
    select(&store, cx, second.id());
    fs::write(&second.session_file, "something else\n").unwrap();
    proxy.hold_answers(Some("DELETE"));
    let asked = target(&store, cx, second.id());
    let mut deleted = store.update(cx, |store, cx| store.delete(&asked, cx));
    run_until(&store, cx, |store| store.agents.is_empty());
    let is_other_closed = |store: &Store| store.closed.as_ref().is_some_and(|closed| closed.agent == "other");
    store.update(cx, |store, cx| store.select("other".into(), cx));
    run_until(&store, cx, is_other_closed);
    proxy.hold_answers(None);
    wait(cx, |_| block_on(poll_once(&mut deleted)).is_some());
    assert!(store.read_with(cx, |store, _| is_other_closed(store)));
}

#[gpui::test]
fn what_was_asked_about_is_deleted_whatever_its_agent_has_by_then(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let [first, second] = [0, 1].map(|ix| &harness.conversations[ix]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, first.id());
    let asked = target(&store, cx, first.id());
    // The agent goes to a new session.
    block_on(harness.api.new_session(first.id())).unwrap();
    let moved = |store: &Store| {
        let file = store.session_file(first.id());
        file.is_some_and(|file| *file != first.session_file)
    };
    run_until(&store, cx, moved);
    drop(store.update(cx, |store, cx| store.delete(&asked, cx)));
    run_until(&store, cx, |store| !store.sessions.contains_key(&first.session_file));
    assert!(!first.has_file() && second.has_file());
    // It runs on, on screen.
    assert!(store.read_with(cx, |store, _| store.is_open(first.id()) && moved(store)));
    assert_eq!(harness.snapshot(first.id()).agent.status, "ready");
}

#[gpui::test]
fn one_that_is_gone_takes_nothing_with_it(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:3"]);
    let proxy = Proxy::new(&harness);
    let [first, second, third] = [0, 1, 2].map(|ix| &harness.conversations[ix]);
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    let asked = target(&store, cx, second.id());
    block_on(harness.api.delete_session(&second.session_file)).unwrap();
    run_until(&store, cx, |store| store.agents.len() == 2);
    let mut deleted = store.update(cx, |store, cx| store.delete(&asked, cx));
    wait(cx, |_| block_on(poll_once(&mut deleted)).is_some());
    assert!(first.has_file() && third.has_file());
    assert_eq!(store.read_with(cx, |store, _| store.agents.len()), 2);
}

#[gpui::test]
fn the_draft_of_a_deleted_conversation_goes_with_it(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let [first, second] = [0, 1].map(|ix| &harness.conversations[ix]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, second.id());
    type_text(cx, "kept");
    select(&store, cx, first.id());
    type_text(cx, "dropped");
    let asked = target(&store, cx, first.id());
    drop(store.update(cx, |store, cx| store.delete(&asked, cx)));
    run_until(&store, cx, |store| store.agents.len() == 1);
    // Another conversation brings a new list of agents.
    select(&store, cx, second.id());
    let has_draft = |store: &Store, cx: &gpui_kit::App| store.drafts.read(cx).get(first.id()).is_some();
    wait(cx, |cx| store.read_with(cx, |store, cx| !has_draft(store, cx)));
    assert_eq!(draft_text(&store, cx), "kept");
}
