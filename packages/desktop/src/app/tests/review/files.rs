//! The Files tab: its search. `files/viewer.rs` has the file that is open.

mod viewer;

use pi_code_client::protocol::Git;

use super::*;
use crate::commands::{self, Command};
use crate::review::Files;

fn files(store: &Entity<Store>, cx: &mut VisualTestContext) -> Files {
    store.read_with(cx, |store, cx| {
        store.review.read(cx).of(&store.conversation.as_ref().unwrap().agent_id).files.clone()
    })
}

/// The path of the file that is open.
fn open_path(store: &Entity<Store>, cx: &mut VisualTestContext) -> Option<String> {
    files(store, cx).open.map(|file| file.path)
}

fn is_highlighted(cx: &mut VisualTestContext, label: &str) -> bool {
    draw(cx);
    cx.update(|window, _| window.find_by_label(label).selected() == Some(true))
}

/// What the server was asked to search for.
fn searches(proxy: &Proxy) -> Vec<String> {
    let query = |request: String| request.split_once("/files?q=").unwrap().1.to_owned();
    proxy.requests("/files?q=").into_iter().map(query).collect()
}

/// Opens the search as the user does, so that it has the focus.
fn open_search<'a>(
    harness: &Harness,
    cx: &'a mut TestAppContext,
) -> (Proxy, Entity<Store>, &'a mut VisualTestContext) {
    let proxy = Proxy::new(harness);
    let id = harness.conversations[0].id();
    harness.wait_for(id, |s| s.git_status.status().is_some());
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    select(&store, cx, id);
    open_pane(&store, cx, Tab::Changes);
    click_label(cx, "Files");
    settle(cx);
    (proxy, store, cx)
}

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

    // Its files are found and read there too.
    click_label(cx, "Files");
    type_text(cx, "util");
    wait(cx, |cx| shows(cx, "src/lib/util.ts"));
    press(cx, "enter");
    settle(cx);
    number(cx, "file:src/lib/util.ts", Side::New, 1);
}

#[gpui::test]
fn files_are_searched_once_the_typing_pauses(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let (proxy, store, cx) = open_search(&harness, cx);
    assert!(shows(cx, "Type to search files"));
    for letter in ["p", "a", "r", "s", " "] {
        type_text(cx, letter);
    }
    assert_eq!(searches(&proxy), [""; 0], "it waits");
    assert_eq!((files(&store, cx).query.as_str(), draft_text(&store, cx).as_str()), ("pars ", ""));
    wait(cx, |cx| shows(cx, "src/parser.ts"));
    assert_eq!(searches(&proxy), ["pars"]);
    assert!(!shows(cx, "Type to search files"));

    type_text(cx, "zzz");
    wait(cx, |cx| shows(cx, "No matching files"));
    // Escape clears the search, and then what was found goes at once.
    press(cx, "escape");
    assert!(shows(cx, "Type to search files") && !shows(cx, "No matching files"));
    assert_eq!(files(&store, cx).query, "");

    type_text(cx, &"long ".repeat(50));
    let error = "Couldn't search the files: q must be at most 200 characters";
    wait(cx, |cx| shows(cx, error));
}

#[gpui::test]
fn what_was_found_stays_until_the_next_answer_and_one_that_comes_late_is_dropped(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let (proxy, store, cx) = open_search(&harness, cx);
    type_text(cx, "pars");
    wait(cx, |cx| shows(cx, "src/parser.ts"));

    proxy.hold(Some("q=notes"));
    press(cx, "cmd-a");
    type_text(cx, "notes");
    wait(cx, |_| searches(&proxy).len() == 2);
    assert!(shows(cx, "src/parser.ts"));
    // Enter isn't for files found for something else.
    press(cx, "enter");
    assert_eq!(open_path(&store, cx), None);

    press(cx, "cmd-a");
    type_text(cx, "tokens");
    wait(cx, |cx| shows(cx, "src/tokens.ts"));
    proxy.hold(None);
    // The server has answered the former search once it answers one made after it was let go.
    type_text(cx, ".ts");
    wait(cx, |_| searches(&proxy).len() == 4);
    settle(cx);
    assert!(shows(cx, "src/tokens.ts") && !shows(cx, "src/notes.ts"));
    // A click is for what is seen.
    type_text(cx, "x");
    click_label(cx, "src/tokens.ts");
    assert_eq!(open_path(&store, cx).as_deref(), Some("src/tokens.ts"));
}

#[gpui::test]
fn a_file_is_opened_with_the_keyboard_and_the_search_is_as_it_was_after(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let folder = &harness.conversations[0].cwd;
    std::fs::write(format!("{folder}/src/other-name.ts"), "One line\n").unwrap();
    let (proxy, store, cx) = open_search(&harness, cx);
    type_text(cx, "name");
    let paths = ["src/new-name.ts", "src/other-name.ts"];
    wait(cx, |cx| paths.iter().all(|path| shows(cx, path)));
    let first = paths.into_iter().find(|path| is_highlighted(cx, path)).unwrap();
    let second = paths.into_iter().find(|path| *path != first).unwrap();
    press(cx, "down");
    assert!(is_highlighted(cx, second));
    press(cx, "enter");
    assert_eq!(open_path(&store, cx).as_deref(), Some(second));

    click_label(cx, "Back to search");
    assert_eq!(open_path(&store, cx), None);
    assert!(is_highlighted(cx, second), "nothing is searched again");
    press(cx, "up");
    assert!(is_highlighted(cx, first), "the field has the focus");
    press(cx, "down");
    // Another tab keeps it too, and coming back with a click gives the focus to the field again.
    click_label(cx, "Changes");
    click_label(cx, "Files");
    assert!(is_highlighted(cx, second));
    assert_eq!(searches(&proxy), ["name"]);
    type_text(cx, ".");
    assert_eq!(files(&store, cx).query, "name.");
    wait(cx, |_| searches(&proxy).len() == 2);
    settle(cx);

    // Refresh searches again: this file is new.
    std::fs::write(format!("{folder}/name.txt"), "New.\n").unwrap();
    refresh(cx);
    assert!(shows(cx, "name.txt"));
    assert_eq!(searches(&proxy), ["name", "name.", "name."]);
}

#[gpui::test]
fn escape_leaves_an_empty_search_for_the_composer(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let (_, store, cx) = open_search(&harness, cx);
    type_text(cx, "a");
    press(cx, "escape");
    type_text(cx, "b");
    assert_eq!(files(&store, cx).query, "b", "the first only clears");
    press(cx, "escape escape");
    draw(cx);
    type_text(cx, "typed");
    assert_eq!((files(&store, cx).query.as_str(), draft_text(&store, cx).as_str()), ("", "typed"));

    // In a narrow window the pane is in the composer's place.
    cx.simulate_resize(size(px(800.), px(600.)));
    click_label(cx, "Files");
    press(cx, "escape");
    draw(cx);
    assert!(shows(cx, "Message") && !shows(cx, "Close pane"));
    type_text(cx, " more");
    assert_eq!(draft_text(&store, cx), "typed more");
}

#[gpui::test]
fn the_search_takes_the_focus_only_when_the_tab_is_picked(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review", "history"]);
    let id = harness.conversations[0].id();
    let (store, cx) = open_review(&harness, Tab::Files, cx);
    type_text(cx, "typed");
    assert_eq!((files(&store, cx).query.as_str(), draft_text(&store, cx).as_str()), ("", "typed"));

    // The tab shown takes a click as well.
    click_label(cx, "Files");
    type_text(cx, "util");
    wait(cx, |cx| shows(cx, "src/lib/util.ts"));
    // Coming back to the conversation shows what was searched for, with the focus in the composer.
    select(&store, cx, harness.conversations[1].id());
    select(&store, cx, id);
    wait(cx, |cx| shows(cx, "src/lib/util.ts"));
    type_text(cx, " more");
    assert_eq!((files(&store, cx).query.as_str(), draft_text(&store, cx).as_str()), ("util", "typed more"));
}

/// Picks the command in the palette.
fn pick_open_file(cx: &mut VisualTestContext) {
    press(cx, "cmd-p");
    type_text(cx, "open file");
    press(cx, "enter");
    settle(cx);
}

#[gpui::test]
fn the_palette_opens_the_search_with_nothing_typed(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let id = harness.conversations[0].id();
    harness.wait_for(id, |s| s.git_status.status().is_some());
    let (store, cx) = open_window(&harness, cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    let is_available =
        |cx: &mut VisualTestContext| cx.update(|_, cx| commands::is_available(Command::OpenFile, cx));
    assert!(!is_available(cx), "there is no conversation to search in");
    select(&store, cx, id);
    assert!(is_available(cx));

    // From the composer, with the pane closed.
    pick_open_file(cx);
    type_text(cx, "util");
    wait(cx, |cx| shows(cx, "src/lib/util.ts"));
    assert_eq!((files(&store, cx).query.as_str(), draft_text(&store, cx).as_str()), ("util", ""));

    // From a file.
    press(cx, "enter");
    wait(cx, |cx| shows(cx, "Back to search"));
    assert_eq!(open_path(&store, cx).as_deref(), Some("src/lib/util.ts"));
    pick_open_file(cx);
    assert!(shows(cx, "Type to search files") && !shows(cx, "src/lib/util.ts"));
    type_text(cx, "pars");
    assert_eq!((files(&store, cx).query.as_str(), open_path(&store, cx)), ("pars", None));

    // From another tab, and from the search itself.
    click_label(cx, "Changes");
    for _ in 0..2 {
        pick_open_file(cx);
        assert!(shows(cx, "Type to search files"));
        type_text(cx, "name");
        assert_eq!(files(&store, cx).query, "name");
    }

    // In a narrow window the pane is in the conversation's place.
    press(cx, "escape escape");
    cx.simulate_resize(size(px(800.), px(600.)));
    pick_open_file(cx);
    type_text(cx, "name");
    assert_eq!((files(&store, cx).query.as_str(), draft_text(&store, cx).as_str()), ("name", ""));
}
