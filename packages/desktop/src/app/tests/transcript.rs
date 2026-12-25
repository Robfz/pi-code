//! What the transcript shows.

use super::proxy::Proxy;
use super::*;

/// The text shown of the block in the last row.
fn last_text(store: &Entity<Store>, cx: &mut VisualTestContext) -> Option<String> {
    store.read_with(cx, |store, cx| {
        let conversation = store.conversation.as_ref()?;
        let row = conversation.row(conversation.list.item_count().checked_sub(1)?)?;
        Some(conversation.streamed_view(&row.key)?.read(cx).rendered_text().as_str().to_owned())
    })
}

#[gpui::test]
fn the_end_of_an_answer_that_arrives_with_its_commit_is_shown(cx: &mut TestAppContext) {
    let harness = Harness::start(&["long-stream@20"]);
    let id = harness.conversations[0].id();
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, id);
    send_prompt(&store, cx, id);
    run_until(&store, cx, |store| store.session().unwrap().live.streaming.is_some());
    wait(cx, |cx| last_text(&store, cx).is_some_and(|text| text.contains("Server entry point")));
    assert!(!last_text(&store, cx).unwrap().contains("The change"));
    // The rest is one batch.
    harness.wait_for(id, |s| !s.agent.is_streaming);
    run_until(&store, cx, |store| !is_running(store));
    let RowKind::Text { text } = store.read_with(cx, |store, _| {
        let conversation = store.conversation.as_ref().unwrap();
        conversation.row(conversation.list.item_count() - 1).unwrap().kind.clone()
    }) else {
        panic!("not the answer")
    };
    let last_words = text.trim_end().rsplit('\n').next().unwrap();
    let shown = last_text(&store, cx).unwrap();
    assert!(shown.trim_end().ends_with(last_words), "{shown}");
}

#[gpui::test]
fn a_snapshot_that_cannot_be_read_can_be_asked_for_again(cx: &mut TestAppContext) {
    let harness = Harness::start(&["history"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    proxy.garble_snapshots(true);
    store.update(cx, |store, cx| store.select(harness.conversations[0].id().to_owned(), cx));
    wait(cx, |cx| shows(cx, "Try again"));
    proxy.garble_snapshots(false);
    cx.update(|window, cx| window.click("retry", cx));
    run_until(&store, cx, |store| store.session().is_some());
    assert!(!shows(cx, "Try again") && shows(cx, "Message"));
}
