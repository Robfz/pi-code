//! Making and removing worktrees.

use futures_lite::future::{block_on, poll_once};

use super::proxy::Proxy;
use super::*;

#[gpui::test]
fn one_worktree_is_removed_at_a_time(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let proxy = Proxy::new(&harness);
    let [fix, docs] = ["Fix the parser", "Write the docs"].map(|title| harness.titled(title));
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    select(&store, cx, fix.id());

    // Refused, as it has changes: everything is still there.
    let mut refused = store.update(cx, |store, cx| store.remove_worktree(&docs.cwd, false, cx)).unwrap();
    let mut error = None;
    wait(cx, |_| {
        error = block_on(poll_once(&mut refused));
        error.is_some()
    });
    assert_eq!(error.unwrap().unwrap_err().code(), Some("worktree_dirty"));
    assert!(docs.has_file());

    // Its conversation is closed before the folder goes, and its session with it.
    proxy.hold_answers(Some("DELETE"));
    drop(store.update(cx, |store, cx| store.remove_worktree(&fix.cwd, false, cx)).unwrap());
    store.update(cx, |store, cx| {
        assert_eq!(store.removing(), Some(fix.cwd.as_str()));
        assert!(store.remove_worktree(&docs.cwd, true, cx).is_none());
    });
    run_until(&store, cx, |store| store.closed.is_some());
    assert!(!store.read_with(cx, |store, _| store.can_reopen()));
    proxy.hold_answers(None);
    run_until(&store, cx, |store| store.removing().is_none());
    assert!(!fix.has_file() && docs.has_file());
    assert!(!store.read_with(cx, |store, _| store.can_reopen()));
}
