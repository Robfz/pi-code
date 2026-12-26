//! The sidebar: its groups, pins and what its rows open, by way of the store, and how it shows them (`view`).

use futures_lite::future::block_on;
use pi_code_client::overview::Row;
use pi_code_client::protocol::SidebarPatch;

use super::proxy::Proxy;
use super::*;
use crate::store::{Failed, OverviewChanged};

mod strip;
mod view;

fn row(store: &Entity<Store>, cx: &mut VisualTestContext, title: &str) -> Row {
    store.read_with(cx, |store, _| {
        let overview = store.overview();
        let mut rows = overview.folders().flat_map(|folder| &folder.rows);
        Row::clone(rows.find(|row| &*row.title == title).expect(title))
    })
}

fn open(store: &Entity<Store>, cx: &mut VisualTestContext, title: &str) {
    let row = row(store, cx, title);
    store.update(cx, |store, cx| store.open_row(&row, cx));
}

/// Which groups are collapsed, by their label.
fn collapsed(store: &Store) -> Vec<String> {
    let overview = store.overview();
    let collapsed = overview.groups.iter().filter(|group| group.collapsed);
    collapsed.map(|group| group.label.to_string()).collect()
}

#[gpui::test]
fn a_change_shows_at_once_and_is_undone_when_it_is_refused(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout", "history"]);
    let proxy = Proxy::new(&harness);
    let [repo, folder] = [4, 5].map(|ix| harness.conversations[ix].cwd.as_str());
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    let failures = count_events::<Failed>(&store, cx);

    // Two in a row, of which the first is refused, and a pin of another client's before the answers.
    proxy.hold(Some("PATCH"));
    proxy.fail(Some(format!("\"{repo}\":true").leak()));
    store.update(cx, |store, cx| {
        store.set_collapsed(repo, true, cx);
        store.set_collapsed(folder, true, cx);
        assert_eq!(collapsed(store), ["p-1", "p-2"]);
    });
    block_on(harness.api.patch_sidebar(&SidebarPatch::pin(repo, true))).unwrap();
    run_until(&store, cx, |store| store.overview().groups[0].pinned);
    assert_eq!(store.read_with(cx, |store, _| collapsed(store)), ["p-1", "p-2"]);
    assert_eq!(proxy.requests("PATCH").len(), 1);
    proxy.hold(None);
    run_until(&store, cx, |store| failures.get() == 1 && collapsed(store) == ["p-2"]);
    run_until(&store, cx, |_| proxy.requests("PATCH").len() == 2);
    let is_known = |store: &Store| {
        let known = block_on(harness.api.patch_sidebar(&SidebarPatch::default())).unwrap();
        known.collapsed == [folder] && *store.sidebar() == known
    };
    run_until(&store, cx, is_known);
}

#[gpui::test]
fn a_change_is_told_once(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout", "history"]);
    let [repo, folder] = [4, 5].map(|ix| harness.conversations[ix].cwd.as_str());
    let (store, cx) = open_listed(harness.api.clone(), cx);
    block_on(harness.api.patch_sidebar(&SidebarPatch::collapse(folder, true))).unwrap();
    run_until(&store, cx, |store| collapsed(store) == ["p-2"]);
    let changes = count_events::<OverviewChanged>(&store, cx);
    let before = |cx: &mut VisualTestContext| store.read_with(cx, |store, _| store.overview());
    let mut expected = 0;
    for is_collapsed in [true, false] {
        store.update(cx, |store, cx| store.set_collapsed(repo, is_collapsed, cx));
        // Neither for the answer nor for the frame.
        expected += 1;
        let made = before(cx);
        run_until(&store, cx, Store::is_idle);
        // One of another client's comes after both.
        assert!(Rc::ptr_eq(&made, &before(cx)));
        block_on(harness.api.patch_sidebar(&SidebarPatch::collapse(folder, !is_collapsed))).unwrap();
        run_until(&store, cx, |store| collapsed(store).contains(&"p-2".to_owned()) != is_collapsed);
        expected += 1;
        assert_eq!(changes.get(), expected);
    }
    // As it is already.
    store.update(cx, |store, cx| store.set_collapsed(repo, false, cx));
    run_until(&store, cx, Store::is_idle);
    assert_eq!(changes.get(), expected);
}

#[gpui::test]
fn what_another_client_undid_while_the_stream_was_lost_is_undone(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat", "history"]);
    let proxy = Proxy::new(&harness);
    let [folder, other] = [0, 1].map(|ix| harness.conversations[ix].cwd.as_str());
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    proxy.refuse_streams(true);
    // The stream ends with what it says of this.
    block_on(harness.api.patch_sidebar(&SidebarPatch::collapse(other, true))).unwrap();
    run_until(&store, cx, |store| store.connection == Connection::Reconnecting);
    store.update(cx, |store, cx| store.set_collapsed(folder, true, cx));
    run_until(&store, cx, Store::is_idle);
    assert_eq!(store.read_with(cx, |store, _| collapsed(store)), ["p-1"]);
    block_on(harness.api.patch_sidebar(&SidebarPatch::collapse(folder, false))).unwrap();
    proxy.refuse_streams(false);
    run_until(&store, cx, |store| store.connection == Connection::Live);
    run_until(&store, cx, |store| collapsed(store) == ["p-2"]);
}

#[gpui::test]
fn a_conversation_opens_its_groups_once(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout", "history"]);
    let [main, other] = [0, 5].map(|ix| harness.conversations[ix].id());
    let repo = &harness.titled("Set up the repository").cwd;
    let mut patch = SidebarPatch::collapse(repo, true);
    patch.merge(SidebarPatch::collapse(&harness.conversations[5].cwd, true));
    block_on(harness.api.patch_sidebar(&patch)).unwrap();
    let (store, cx) = open_listed(harness.api.clone(), cx);
    assert_eq!(store.read_with(cx, |store, _| collapsed(store).len()), 2);

    select(&store, cx, main);
    assert_eq!(store.read_with(cx, |store, _| collapsed(store)), ["p-2"]);
    // It stays as the user has it from there on.
    store.update(cx, |store, cx| store.set_collapsed(repo, true, cx));
    send_prompt(&store, cx, main);
    run_until(&store, cx, |store| store.session().unwrap().transcript.entries.len() == 4);
    assert_eq!(store.read_with(cx, |store, _| collapsed(store).len()), 2);
    select(&store, cx, other);
    select(&store, cx, main);
    // What the stream said before the server had the change can still come after its answer.
    run_until(&store, cx, |store| collapsed(store).is_empty());
}

#[gpui::test]
fn a_row_opens_by_what_it_is_one_at_a_time(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let proxy = Proxy::new(&harness);
    let main = harness.titled("Plan the release").id();
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    open(&store, cx, "Plan the release");
    assert_eq!(store.read_with(cx, |store, _| open_id(store).map(str::to_owned)).as_deref(), Some(main));

    // A session is resumed. Until then its row works, and no other opens.
    proxy.hold(Some("POST /api/agents {"));
    open(&store, cx, "Write the docs");
    let docs = &harness.titled("Write the docs").session_file;
    store.read_with(cx, |store, _| {
        assert_eq!(store.opening().unwrap().key.as_ref(), Some(docs));
        assert_eq!(store.overview().row(docs).unwrap().status.label(), "Working");
    });
    open(&store, cx, "Fix the parser");
    assert!(store.read_with(cx, |store, _| store.is_open(main)));
    proxy.hold(None);
    let is_docs_open =
        |store: &Store| store.session().is_some_and(|s| s.agent.session_file.as_ref() == Some(docs));
    run_until(&store, cx, is_docs_open);
    assert!(store.read_with(cx, |store, _| store.opening().is_none()));

    // One whose folder is gone isn't.
    open(&store, cx, "Try another cache");
    assert!(store.read_with(cx, |store, _| store.opening().is_none() && is_docs_open(store)));
    assert_eq!(proxy.requests("POST /api/agents {").len(), 1);
}

#[gpui::test]
fn what_is_resumed_does_not_open_over_a_conversation_opened_since(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let proxy = Proxy::new(&harness);
    let main = harness.titled("Plan the release").id();
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    proxy.hold(Some("POST /api/agents {"));
    open(&store, cx, "Write the docs");
    select(&store, cx, main);
    proxy.hold(None);
    run_until(&store, cx, |store| store.opening().is_none() && store.agents.len() == 3);
    assert!(store.read_with(cx, |store, _| store.is_open(main)));
}

#[gpui::test]
fn an_agent_that_exited_is_restarted_and_a_failure_is_told(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let proxy = Proxy::new(&harness);
    let id = harness.conversations[0].id();
    drop(harness.api.prompt(id, "crash", &[], None));
    let exited = harness.wait_for(id, |s| s.agent.status == "exited").agent;
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    let failures = count_events::<Failed>(&store, cx);
    proxy.fail(Some("/restart"));
    open(&store, cx, "Question 1");
    run_until(&store, cx, |store| failures.get() == 1 && store.opening().is_none());
    assert!(store.read_with(cx, |store, _| store.conversation.is_none()));
    proxy.fail(None);
    open(&store, cx, "Question 1");
    run_until(&store, cx, |store| {
        store.session().is_some_and(|s| s.is_ready() && s.agent.started_at != exited.started_at)
    });
}

#[gpui::test]
fn a_folder_opens_its_latest_conversation_or_starts_one(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    let fix = harness.titled("Fix the parser");
    store.update(cx, |store, cx| store.open_folder(&fix.cwd, cx));
    assert!(store.read_with(cx, |store, _| store.is_open(fix.id())));
    // It is there already, and nothing can start in one that is gone.
    store.update(cx, |store, cx| {
        store.open_folder(&fix.cwd, cx);
        store.open_folder(&harness.titled("Try another cache").cwd, cx);
        assert!(store.opening().is_none());
    });
    // A main checkout without conversations is there because the others say where it is.
    let main = harness.titled("Plan the release");
    block_on(harness.api.delete_session(&main.session_file)).unwrap();
    run_until(&store, cx, |store| store.overview().folder(&main.cwd).is_some_and(|f| f.rows.is_empty()));
    store.update(cx, |store, cx| store.open_folder(&main.cwd, cx));
    run_until(&store, cx, |store| store.session().is_some_and(|s| s.is_ready() && s.agent.cwd == main.cwd));
}

#[gpui::test]
fn a_streamed_word_changes_nothing_in_the_lists(cx: &mut TestAppContext) {
    let harness = Harness::start(&["long-stream@20"]);
    let proxy = Proxy::new(&harness);
    let id = harness.conversations[0].id();
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    select(&store, cx, id);
    proxy.stall_after(Some("\"text_delta\""));
    send_prompt(&store, cx, id);
    run_until(&store, cx, |store| {
        proxy.is_stalled() && store.session().is_some_and(|s| s.live.streaming.is_some())
    });
    let changes = count_events::<OverviewChanged>(&store, cx);
    let before = store.read_with(cx, |store, _| store.overview());
    let text = |store: &Store| serde_json::to_string(&store.session().unwrap().live.streaming).unwrap();
    for _ in 0..5 {
        let shown = store.read_with(cx, |store, _| text(store));
        proxy.let_through();
        run_until(&store, cx, |store| text(store) != shown);
    }
    assert_eq!(changes.get(), 0);
    assert!(store.read_with(cx, |store, _| Rc::ptr_eq(&store.overview(), &before)));
    proxy.stall_after(None);
}
