//! The Files tab.

use pi_code_client::protocol::Git;

use super::*;

#[gpui::test]
fn outside_a_repository_files_is_in_the_place_of_changes(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let id = harness.conversations[0].id();
    let (store, cx) = open_review(&harness, Tab::Changes, cx);
    std::fs::remove_dir_all(format!("{}/.git", harness.conversations[0].cwd)).unwrap();
    send_prompt(&store, cx, id);
    run_until(&store, cx, |store| matches!(store.session().unwrap().git_status, Git::NoRepository));
    draw(cx);
    let tab = |cx: &mut VisualTestContext, label: &str| {
        cx.update(|window, _| {
            let tab = window.find_by_label(label);
            (tab.disabled(), tab.selected())
        })
    };
    assert_eq!(tab(cx, "Changes"), (Some(true), Some(false)));
    assert_eq!(tab(cx, "Files").1, Some(true));
    click_label(cx, "Changes");
    assert_eq!(tab(cx, "Files").1, Some(true));
}
