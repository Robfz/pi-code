//! The tabs of pull requests.

use super::*;

#[gpui::test]
fn a_pull_request_has_a_tab_until_it_is_closed(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let (store, cx) = open_review(&harness, Tab::Changes, cx);
    store.update(cx, |store, cx| store.open_pr(7, cx));
    draw(cx);
    assert!(shows(cx, "#7") && shows(cx, "Loading"));
    wait(cx, |cx| shows(cx, "Go to Added src/cache.ts"));
    // Its head isn't on disk, so the reference names it.
    let head = store.read_with(cx, |store, _| store.open_prs()[0].head_sha.clone());
    go_to(cx, "Added src/cache.ts");
    pick(cx, "src/cache.ts", Side::New, 2, 4);
    let text = draft_text(&store, cx);
    let (rev, rest) = text.trim_start_matches('@').split_once(':').unwrap();
    assert!(head.starts_with(rev) && rest == "./src/cache.ts:2-4 ", "{text}");

    click_label(cx, "Close #7");
    wait(cx, |cx| !shows(cx, "#7"));
    assert!(shows(cx, "Go to Modified data/words.ts"), "back on Changes");
}
