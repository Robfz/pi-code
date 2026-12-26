//! What is left of a conversation that was closed elsewhere while it was on screen.

use std::fs;

use futures_lite::future::block_on;
use pi_code_client::protocol::AgentInfo;
use serde_json::json;

use super::proxy::Proxy;
use super::sessions::{click, has_dialog};
use super::*;
use crate::store::Closed;

#[gpui::test]
fn one_closed_elsewhere_can_be_reopened(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let [first, second] = [0, 1].map(|ix| &harness.conversations[ix]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, first.id());
    block_on(harness.api.close_agent(first.id())).unwrap();
    run_until(&store, cx, |store| store.closed.is_some());
    store.read_with(cx, |store, _| {
        let expected = Closed {
            agent: first.id().to_owned(),
            title: "Question 1".into(),
            cwd: first.cwd.clone(),
            session_file: Some(first.session_file.clone()),
        };
        assert_eq!(store.closed.as_ref(), Some(&expected));
        assert!(store.conversation.is_none() && store.can_reopen());
    });
    store.update(cx, |store, cx| store.reopen(cx));
    let file = Some(&first.session_file);
    run_until(&store, cx, |store| store.session().is_some_and(|s| s.agent.session_file.as_ref() == file));
    assert!(store.read_with(cx, |store, _| store.closed.is_none() && store.opening().is_none()));

    // Another that is opened takes its place.
    let id = store.read_with(cx, |store, _| open_id(store).unwrap().to_owned());
    block_on(harness.api.close_agent(&id)).unwrap();
    run_until(&store, cx, |store| store.closed.is_some());
    select(&store, cx, second.id());
    assert!(store.read_with(cx, |store, _| store.closed.is_none()));
}

#[gpui::test]
fn one_without_a_session_can_not(cx: &mut TestAppContext) {
    let harness = Harness::start(&["history", "chat"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    // Fake pi says a file that isn't there.
    select(&store, cx, harness.conversations[0].id());
    block_on(harness.api.close_agent(harness.conversations[0].id())).unwrap();
    run_until(&store, cx, |store| store.closed.is_some());
    assert!(!store.read_with(cx, |store, _| store.can_reopen()));

    let chat = &harness.conversations[1];
    select(&store, cx, chat.id());
    block_on(harness.api.close_agent(chat.id())).unwrap();
    run_until(&store, cx, |store| store.closed.is_some() && store.can_reopen());
    // Nor in a folder that is gone.
    store.update(cx, |store, _| {
        let is_offered = |store: &mut Store, folder: bool, worktree: bool| {
            let session = store.sessions.get_mut(&chat.session_file).unwrap();
            session.missing = folder;
            let layout = json!({ "repo": "/r", "role": "worktree", "main": "/r", "worktrees": "/r",
                "missing": worktree });
            session.layout = serde_json::from_value(layout).unwrap();
            store.can_reopen()
        };
        assert!(!is_offered(store, true, false) && !is_offered(store, false, true));
        assert!(is_offered(store, false, false));
    });
    // Its session is deleted meanwhile.
    fs::remove_file(&chat.session_file).unwrap();
    run_until(&store, cx, |store| !store.can_reopen());
}

#[gpui::test]
fn one_closed_while_the_stream_was_lost_is_noticed(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let proxy = Proxy::new(&harness);
    let [first, second] = [0, 1].map(|ix| &harness.conversations[ix]);
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    // Gone from the next baseline.
    select(&store, cx, second.id());
    select(&store, cx, first.id());
    proxy.hold_streams(true);
    store.update(cx, |store, cx| store.select(second.id().to_owned(), cx));
    block_on(harness.api.close_agent(second.id())).unwrap();
    proxy.hold_streams(false);
    run_until(&store, cx, |store| store.closed.is_some());
    assert!(store.read_with(cx, |store, _| store.can_reopen()));

    // Gone before its snapshot was read.
    let title = |store: &Store| store.closed.as_ref().map(|closed| closed.title.clone());
    store.update(cx, |store, cx| store.select("unknown".into(), cx));
    assert!(store.read_with(cx, |store, _| store.closed.is_none()));
    run_until(&store, cx, |store| title(store) == Some("New conversation".into()));
    assert!(!store.read_with(cx, |store, _| store.can_reopen()));
}

#[gpui::test]
fn one_closed_here_leaves_the_start_screen(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let id = harness.conversations[0].id();
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, id);
    drop(store.update(cx, |store, cx| store.close(id, cx)));
    run_until(&store, cx, |store| store.agents.is_empty() && store.conversation.is_none());
    assert!(store.read_with(cx, |store, _| store.closed.is_none()));
}

#[gpui::test]
fn it_says_so_and_offers_what_there_is(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let proxy = Proxy::new(&harness);
    let [first, second] = [0, 1].map(|ix| &harness.conversations[ix]);
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    let is_shown = |cx: &mut VisualTestContext| shows(cx, "Conversation closed");
    select(&store, cx, first.id());
    assert!(!is_shown(cx));
    block_on(harness.api.close_agent(first.id())).unwrap();
    wait(cx, |cx| is_shown(cx) && shows(cx, "Reopen"));

    // Asked twice, it is resumed once.
    proxy.hold(Some("POST /api/agents {"));
    click(cx, "Reopen");
    click(cx, "Reopen");
    assert!(comes_to_rest(cx));
    proxy.hold(None);
    run_until(&store, cx, |store| store.session().is_some());
    wait(cx, |cx| !is_shown(cx));
    assert_eq!(proxy.requests("POST /api/agents {").len(), 1);

    // Its session is deleted while it is there.
    let id = store.read_with(cx, |store, _| open_id(store).unwrap().to_owned());
    block_on(harness.api.close_agent(&id)).unwrap();
    wait(cx, |cx| is_shown(cx) && shows(cx, "Reopen"));
    block_on(harness.api.delete_session(&first.session_file)).unwrap();
    wait(cx, |cx| is_shown(cx) && !shows(cx, "Reopen"));

    // The last one: the sidebar has the same button.
    click(cx, "New conversation");
    wait(cx, has_dialog);
    press(cx, "escape");
    select(&store, cx, second.id());
    wait(cx, |cx| !is_shown(cx));
}

#[gpui::test]
fn what_was_written_is_there_once_it_is_reopened(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let proxy = Proxy::new(&harness);
    let [first, second] = [0, 1].map(|ix| &harness.conversations[ix]);
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    select(&store, cx, second.id());
    type_text(cx, "unsent");
    // A new list of agents, without it.
    select(&store, cx, first.id());
    proxy.hold_streams(true);
    store.update(cx, |store, cx| store.select(second.id().to_owned(), cx));
    block_on(harness.api.close_agent(second.id())).unwrap();
    proxy.hold_streams(false);
    run_until(&store, cx, |store| store.closed.is_some());
    // One that can't be reopened is as it was.
    proxy.fail(Some("POST /api/agents {"));
    store.update(cx, |store, cx| store.reopen(cx));
    run_until(&store, cx, |store| store.opening().is_none());
    proxy.fail(None);
    click(cx, "Reopen");
    let is_second = |agent: &AgentInfo| agent.session_file.as_ref() == Some(&second.session_file);
    run_until(&store, cx, |store| store.session().is_some_and(|s| is_second(&s.agent) && s.is_ready()));
    assert_eq!(draft_text(&store, cx), "unsent");
    type_text(cx, "!");
    assert_eq!(draft_text(&store, cx), "unsent!");

    // Also when the user is elsewhere by then, with another list in between.
    let id = store.read_with(cx, |store, _| open_id(store).unwrap().to_owned());
    block_on(harness.api.close_agent(&id)).unwrap();
    run_until(&store, cx, |store| store.closed.is_some());
    proxy.hold(Some("POST /api/agents {"));
    store.update(cx, |store, cx| store.reopen(cx));
    select(&store, cx, first.id());
    run_until(&store, cx, |store| !store.is_behind());
    proxy.hold(None);
    let reopened = |store: &Store| store.agents.values().find(|agent| is_second(agent)).map(|a| a.id.clone());
    run_until(&store, cx, |store| store.opening().is_none() && reopened(store).is_some());
    assert_eq!(draft_text(&store, cx), "");
    let id = store.read_with(cx, |store, _| reopened(store).unwrap());
    select(&store, cx, &id);
    assert_eq!(draft_text(&store, cx), "unsent!");
}

#[gpui::test]
fn nothing_is_reopened_while_another_opens(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let proxy = Proxy::new(&harness);
    let conversation = &harness.conversations[0];
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    select(&store, cx, conversation.id());
    block_on(harness.api.close_agent(conversation.id())).unwrap();
    wait(cx, |cx| shows(cx, "Reopen"));
    proxy.hold(Some("POST /api/agents {"));
    store.update(cx, |store, cx| store.start_in(&conversation.cwd, cx));
    let is_off = cx.update(|window, cx| {
        window.render_frame(cx);
        window.find_by_label("Reopen").disabled() == Some(true)
    });
    assert!(is_off);
    store.update(cx, |store, cx| {
        store.reopen(cx);
        assert_eq!(store.opening().unwrap().key, None);
    });
    proxy.hold(None);
    run_until(&store, cx, |store| store.session().is_some());
    assert_eq!(proxy.requests("POST /api/agents {").len(), 1);
}
