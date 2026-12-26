//! The sidebar while it is closed, and the focus when it is opened or closed.

use super::super::sessions::click;
use super::*;
use crate::commands::{self, Command};

fn toggle(cx: &mut VisualTestContext) {
    cx.update(|window, cx| commands::run(Command::ToggleSidebar, window, cx));
    cx.run_until_parked();
    cx.update(|window, cx| window.render_frame(cx));
}

fn is_focused(cx: &mut VisualTestContext, id: &'static str) -> bool {
    cx.update(|window, _| window.try_find(id).is_some_and(|button| button.focused() == Some(true)))
}

#[gpui::test]
fn running_conversations_have_the_numbers_of_their_keys(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:12", "layout"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    toggle(cx);
    let labels = |store: &Store| -> Vec<String> {
        let overview = store.overview();
        let running = overview.running.iter().enumerate();
        running.map(|(ix, row)| format!("{} {} ({}), Idle", ix + 1, row.row.title, row.folder)).collect()
    };
    let has = |labels: &[String], end: &str| labels.iter().any(|label| label.ends_with(end));
    run_until(&store, cx, |store| {
        let labels = labels(store);
        labels.len() == 14
            && has(&labels, " Fix the parser (p-2/fix-parser), Idle")
            && has(&labels, " Question 12 (p-1), Idle")
    });
    let expected = store.read_with(cx, |store, _| labels(store));
    let pills = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.within("running").elements()
        })
    };
    wait(cx, |cx| pills(cx).iter().filter_map(|pill| pill.label()).eq(expected.iter().map(String::as_str)));
    for (ix, label) in expected.iter().enumerate().take(9) {
        click(cx, &expected[9]);
        cx.update(|window, cx| commands::run(Command::GoToConversation(ix as u8 + 1), window, cx));
        let open = store.read_with(cx, |store, _| open_id(store).unwrap().to_owned());
        let selected: Vec<_> = pills(cx).iter().map(|pill| pill.selected() == Some(true)).collect();
        assert_eq!(selected.iter().position(|is_selected| *is_selected), Some(ix), "{label}");
        click(cx, &expected[9]);
        click(cx, label);
        assert!(store.read_with(cx, |store, _| store.is_open(&open)), "{label}");
    }
    assert!(shows(cx, "Connected") && shows(cx, "New conversation"));
    assert!(!shows(cx, "Search"));
}

#[gpui::test]
fn the_focus_goes_with_the_sidebar_and_stays_elsewhere(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, harness.conversations[0].id());
    type_text(cx, "a");
    toggle(cx);
    type_text(cx, "b");
    toggle(cx);
    // A click on the button leaves it in the composer too.
    click(cx, "Toggle sidebar");
    cx.run_until_parked();
    type_text(cx, "c");
    assert_eq!(draft_text(&store, cx), "abc");
    toggle(cx);

    // On a conversation in the list, it goes to the button that opens it again, and from there back.
    let has_row = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            let rows = window.find_all_by_label("Question 2, main, Idle");
            rows.iter().any(|row| row.focused() == Some(true))
        })
    };
    while !has_row(cx) {
        press(cx, "tab");
    }
    toggle(cx);
    assert!(is_focused(cx, "open-sidebar"));
    press(cx, "enter");
    cx.update(|window, cx| window.render_frame(cx));
    assert!(is_focused(cx, "close-sidebar"));
}
