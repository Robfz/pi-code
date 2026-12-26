//! The session's tree in the review pane.

use futures_lite::future::block_on;

use super::review::settle;
use super::sessions::click;
use super::*;
use crate::review::Tab;
use crate::store::TranscriptChanged;

fn shown_tab(store: &Entity<Store>, cx: &mut VisualTestContext) -> Option<Tab> {
    store.read_with(cx, |store, cx| {
        let review = store.review.read(cx).of(open_id(store)?);
        review.pane_open.then_some(review.tab)
    })
}

#[gpui::test]
fn the_command_and_the_menu_open_the_tab(cx: &mut TestAppContext) {
    let harness = Harness::start(&["tree"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, harness.conversations[0].id());
    type_text(cx, "/tree");
    wait(cx, |cx| shows(cx, "/tree"));
    press(cx, "enter");
    settle(cx);
    assert_eq!(shown_tab(&store, cx), Some(Tab::Tree));
    click(cx, "Close pane");
    assert_eq!(shown_tab(&store, cx), None);
    cx.update(|window, cx| window.click("session-menu", cx));
    click(cx, "Session tree");
    assert_eq!(shown_tab(&store, cx), Some(Tab::Tree));
}

#[gpui::test]
fn going_to_another_entry_is_told(cx: &mut TestAppContext) {
    let harness = Harness::start(&["tree"]);
    let id = harness.conversations[0].id();
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, id);
    let changes = count_events::<TranscriptChanged>(&store, cx);
    let gone = block_on(harness.api.navigate_tree(id, "t0000008", false)).unwrap();
    run_until(&store, cx, |store| store.session().is_some_and(|s| s.seq >= gone.seq.unwrap()));
    let leaf = store.read_with(cx, |store, _| store.session().unwrap().transcript.leaf_id.clone());
    assert_eq!((leaf, changes.get() > 0), (gone.leaf_id, true));
}
