//! What crosses the sidebar, the shortcuts, the palette, the tree, the worktrees and deletion, as the user does it.

use std::path::Path;

use futures_lite::future::block_on;
use gpui_kit::base::test_support::{snapshots, texts};
use gpui_kit::test::TestEventExt as _;
use gpui_kit::{Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Role, px, size};
use pi_code_client::protocol::SidebarPatch;

use super::delete::{asks, asks_nothing, can_confirm, confirm};
use super::dialogs::dialog;
use super::keyboard::sign;
use super::proxy::Proxy;
use super::recording::Recording;
use super::review::{open_pane, open_review};
use super::session::choose_in_menu;
use super::sessions::{click, click_in_dialog, has_dialog, in_dialogs, rows};
use super::*;
use crate::review::Tab;
use crate::views::renders::{REVIEW, SIDEBAR, SIDEBAR_ROWS, TREE};

/// Clicks the element named `label` that comes first from the top. A conversation is first under its state, and
/// again in its group.
#[track_caller]
fn click_first(cx: &mut VisualTestContext, label: &str) {
    wait(cx, |cx| shows(cx, label));
    cx.update(|window, cx| {
        let place = window.find_all_by_label(label)[0].bounds().center();
        window.pointer_move(place, None, cx);
        window.pointer_down(place, MouseButton::Left, cx);
        window.pointer_up(place, MouseButton::Left, cx);
    });
    cx.run_until_parked();
}

pub fn has(cx: &mut VisualTestContext, id: &'static str) -> bool {
    cx.update(|window, cx| {
        window.render_frame(cx);
        !window.find_all(id).is_empty()
    })
}

fn exists(path: &str) -> bool {
    Path::new(path).exists()
}

/// The running conversations by their numbers.
fn numbered(store: &Entity<Store>, cx: &mut VisualTestContext) -> Vec<String> {
    store.read_with(cx, |store, _| {
        store.overview().running.iter().map(|listed| listed.row.key.to_string()).collect()
    })
}

/// Types a letter, which has to get to the composer.
#[track_caller]
fn types_in_composer(store: &Entity<Store>, cx: &mut VisualTestContext, after: &str) {
    let before = draft_text(store, cx);
    type_text(cx, "x");
    assert_eq!(draft_text(store, cx), format!("{before}x"), "after {after}");
}

/// Another conversation is prompted by another client, which puts it first.
#[track_caller]
fn put_first(harness: &Harness, store: &Entity<Store>, cx: &mut VisualTestContext, id: &str) {
    drop(harness.api.prompt(id, "More", &[], None));
    run_until(store, cx, |store| {
        store.overview().running.first().is_some_and(|listed| *listed.row.key == *id)
    });
}

// ---------------------------------------------------------------------------
// What is confirmed is what was clicked

#[gpui::test]
fn the_row_whose_button_was_clicked_is_deleted_wherever_it_goes(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:4"]);
    let proxy = Proxy::new(&harness);
    let [one, two, three, four] = [0, 1, 2, 3].map(|ix| &harness.conversations[ix]);
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(1000.)));

    // From where the running ones are.
    click_first(cx, "Delete Question 2 (p-1)");
    asks(cx, "Delete Question 2?");
    put_first(&harness, &store, cx, three.id());
    block_on(harness.api.close_agent(one.id())).unwrap();
    run_until(&store, cx, |store| store.agents.len() == 3);
    confirm(cx, "Delete Question 2?");
    wait(cx, |_| !two.has_file());
    run_until(&store, cx, |store| store.agents.len() == 2 && store.is_idle());
    assert!([one, three, four].iter().all(|other| other.has_file()));

    // From its group, while it comes to need the user, above the others.
    let fail = |cx: &mut VisualTestContext, id: &str| {
        drop(harness.api.prompt(id, "fail", &[], None));
        run_until(&store, cx, |store| {
            let first = store.overview().needs_you.first().map(|listed| listed.row.key.to_string());
            first.as_deref() == Some(id)
        });
    };
    click(cx, "Delete Question 4 (p-1)");
    asks(cx, "Delete Question 4?");
    fail(cx, four.id());
    wait(cx, |cx| {
        let rows = rows(cx);
        rows[0] == "Question 4, p-1, Failed" && rows.contains(&"Question 4, Failed".into())
    });
    confirm(cx, "Delete Question 4?");
    wait(cx, |_| !four.has_file());
    run_until(&store, cx, |store| store.agents.len() == 1 && store.is_idle());
    assert!(one.has_file() && three.has_file());

    // From where it needs the user, before another that does comes above it.
    let one_again = block_on(harness.api.open_session(&one.session_file)).unwrap();
    harness.wait_for(&one_again.id, |s| s.agent.status == "ready");
    fail(cx, three.id());
    click_first(cx, "Delete Question 3 (p-1)");
    asks(cx, "Delete Question 3?");
    fail(cx, &one_again.id);
    assert_eq!(store.read_with(cx, |store, _| store.overview().needs_you.len()), 2);
    confirm(cx, "Delete Question 3?");
    wait(cx, |_| !three.has_file());
    run_until(&store, cx, |store| store.agents.len() == 1 && store.is_idle());
    assert!(one.has_file());
    assert_eq!(proxy.requests("DELETE").len(), 3);
}

#[gpui::test]
fn the_worktree_whose_button_was_clicked_is_removed(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout", "dot-worktrees"]);
    let proxy = Proxy::new(&harness);
    let [docs, other] = [&harness.conversations[2], &harness.conversations[5]];
    let fix = &harness.conversations[1];
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(1300.)));

    click(cx, "Remove worktree p-1/fix-parser");
    asks(cx, "Remove fix-parser?");
    // The other repository, with a worktree of the same name, comes first.
    block_on(harness.api.patch_sidebar(&SidebarPatch::pin(&other.cwd, true))).unwrap();
    put_first(&harness, &store, cx, other.id());
    confirm(cx, "Remove fix-parser?");
    wait(cx, |_| !exists(&fix.cwd));
    run_until(&store, cx, Store::is_idle);
    let same_name = &harness.conversations[6];
    assert!(!fix.has_file() && same_name.has_file() && exists(&same_name.cwd));
    assert!(docs.has_file() && exists(&docs.cwd) && other.has_file());
    assert_eq!(proxy.requests("DELETE").len(), 1);
}

#[gpui::test]
fn a_worktree_is_made_in_the_repository_whose_button_was_clicked(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout", "dot-worktrees"]);
    let [main, container, other] = [0, 4, 5].map(|ix| &harness.conversations[ix]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(1300.)));
    select(&store, cx, main.id());

    click(cx, "New worktree in p-1");
    wait(cx, |cx| shows(cx, "Create worktree"));
    type_text(cx, "new");
    block_on(harness.api.patch_sidebar(&SidebarPatch::pin(&other.cwd, true))).unwrap();
    put_first(&harness, &store, cx, other.id());
    press(cx, "enter");
    let made = format!("{}/new", container.cwd);
    run_until(&store, cx, |store| store.session().is_some_and(|s| s.is_ready() && s.agent.cwd == made));
    wait(cx, |cx| !has_dialog(cx));
    assert!(exists(&made) && !exists(&format!("{}.worktrees/new", other.cwd)));
    // It is in the list and ready to type in.
    wait(cx, |cx| shows(cx, "p-1/new"));
    types_in_composer(&store, cx, "a new worktree");
}

#[gpui::test]
fn shortcuts_do_nothing_over_a_question_from_the_sidebar(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let proxy = Proxy::new(&harness);
    let main = harness.titled("Plan the release");
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(1300.)));
    select(&store, cx, main.id());
    for (button, question) in [
        ("Delete Fix the parser (p-1/fix-parser)", "Delete Fix the parser?"),
        ("Remove worktree p-1/fix-parser", "Remove fix-parser?"),
    ] {
        click(cx, button);
        can_confirm(cx, question);
        for (keys, key) in [("cmd-k b", "B"), ("cmd-k cmd-p", "P"), ("cmd-k 2", "2"), ("cmd-k ]", "]")] {
            press(cx, keys);
            assert_eq!(sign(cx), Some(format!("⌘K {key} is off while a dialog is open")));
        }
        press(cx, "cmd-b cmd-p cmd-2");
        // Nor does a key of the leader's answer it.
        press(cx, "cmd-k enter");
        press(cx, "cmd-k space");
        asks(cx, question);
        assert!(store.read_with(cx, |store, _| store.sidebar_open && store.is_open(main.id())));
        press(cx, "cmd-k escape");
        asks(cx, question);
        press(cx, "escape");
        asks_nothing(cx);
        types_in_composer(&store, cx, question);
    }
    assert!(proxy.requests("DELETE").is_empty());
}

#[gpui::test]
fn the_palette_does_not_open_what_is_being_deleted(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:3"]);
    let proxy = Proxy::new(&harness);
    let [one, two, _] = [0, 1, 2].map(|ix| &harness.conversations[ix]);
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    select(&store, cx, one.id());
    proxy.hold(Some("DELETE"));
    click(cx, "Delete Question 2 (p-1)");
    confirm(cx, "Delete Question 2?");
    asks_nothing(cx);
    click(cx, "Search");
    wait(cx, has_dialog);
    type_text(cx, "question 2");
    press(cx, "enter");
    assert!(has_dialog(cx) && store.read_with(cx, |store, _| store.is_open(one.id())));
    proxy.hold(None);
    run_until(&store, cx, |store| store.is_idle() && store.agents.len() == 2 && store.sessions.len() == 2);
    // Nothing is found, and nothing opens.
    assert!(in_dialogs(cx, "Question 2, main · p-1, Idle").is_empty());
    press(cx, "enter");
    assert!(has_dialog(cx) && store.read_with(cx, |store, _| store.is_open(one.id())));
    press(cx, "escape");
    wait(cx, |cx| !has_dialog(cx));
    types_in_composer(&store, cx, "the palette");
    assert!(!two.has_file());
}

// ---------------------------------------------------------------------------
// One dialog over another

#[gpui::test]
fn a_dialog_that_is_done_closes_itself_alone(cx: &mut TestAppContext) {
    let recording = Recording::renamed("Renamed");
    let harness = Harness::start(&["layout", recording.path()]);
    let proxy = Proxy::new(&harness);
    let docs = harness.titled("Write the docs");
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(1300.)));
    select(&store, cx, harness.conversations.last().unwrap().id());
    proxy.hold_answers(Some("DELETE"));
    click(cx, "Remove worktree p-1/docs");
    confirm(cx, "Remove docs?");
    asks_nothing(cx);
    wait(cx, |cx| !has(cx, "surface"));
    choose_in_menu(cx, "Rename");
    wait(cx, |cx| shows(cx, "Session name"));
    proxy.hold(Some("set_session_name"));
    type_text(cx, "Renamed");
    press(cx, "enter");
    wait(cx, |_| !proxy.requests("set_session_name").is_empty());
    // The worktree has changes, so it is asked about again, over the name.
    proxy.hold_answers(None);
    asks(cx, "Remove docs anyway?");
    proxy.hold(None);
    wait(cx, |cx| !shows(cx, "Session name"));
    can_confirm(cx, "Remove docs anyway?");
    press(cx, "escape");
    asks_nothing(cx);
    wait(cx, |cx| !has(cx, "surface"));
    types_in_composer(&store, cx, "both");
    assert!(exists(&docs.cwd) && docs.has_file());
}

#[gpui::test]
fn a_double_click_on_cancel_leaves_the_dialog_below(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    press(cx, "cmd-k c");
    click_in_dialog(cx, "New worktree in p-1");
    wait(cx, |cx| shows(cx, "Create worktree"));
    // Once the picker has its folders and both are where they go, a click that goes through would start a
    // conversation.
    let cancel = |cx: &mut VisualTestContext| in_dialogs(cx, "Cancel").pop().unwrap().bounds().center();
    wait(cx, |cx| in_dialogs(cx, "p-1/docs").pop().unwrap().bounds().contains(&cancel(cx)));
    let cancel = cancel(cx);
    for click_count in [1, 2] {
        let (position, button, modifiers) = (cancel, MouseButton::Left, Modifiers::default());
        cx.simulate_event(MouseDownEvent { position, button, modifiers, click_count, first_mouse: false });
        cx.simulate_event(MouseUpEvent { position, button, modifiers, click_count });
    }
    wait(cx, |cx| !shows(cx, "Create worktree"));
    assert!(has_dialog(cx) && store.read_with(cx, |store, _| store.opening().is_none()));
    // One that begins there is for the picker.
    let docs = &harness.titled("Write the docs").cwd;
    click_in_dialog(cx, "p-1/docs");
    run_until(&store, cx, |store| store.session().is_some_and(|s| s.agent.cwd == *docs));
}

// ---------------------------------------------------------------------------
// The focus and Escape

#[gpui::test]
fn the_composer_has_the_focus_after_everything_over_it(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout", "tree"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(1300.)));
    select(&store, cx, harness.titled("Plan the cache").id());
    types_in_composer(&store, cx, "opening it");
    for label in [
        "Delete Fix the parser (p-1/fix-parser)",
        "Remove worktree p-1/fix-parser",
        "New worktree in p-1",
        "Search",
        "New conversation",
        "Keyboard shortcuts",
    ] {
        click(cx, label);
        wait(cx, has_dialog);
        press(cx, "escape");
        wait(cx, |cx| !has(cx, "surface"));
        types_in_composer(&store, cx, label);
    }
    for keys in ["cmd-p", "cmd-k c", "cmd-k h"] {
        press(cx, keys);
        wait(cx, has_dialog);
        press(cx, "escape");
        wait(cx, |cx| !has(cx, "surface"));
        types_in_composer(&store, cx, keys);
    }
    // What is done in the sidebar with the pointer leaves it there.
    for label in ["Pin p-1", "Pin p-1", "p-1", "p-1"] {
        click(cx, label);
        types_in_composer(&store, cx, label);
    }

    // The tree takes it when its tab is picked, and gives it back.
    choose_in_menu(cx, "Session tree");
    wait(cx, |cx| shows(cx, "Session tree"));
    types_in_composer(&store, cx, "opening the tree");
    click(cx, "Tree");
    let before = draft_text(&store, cx);
    type_text(cx, "x");
    press(cx, "down up");
    assert_eq!(draft_text(&store, cx), before);
    press(cx, "escape");
    types_in_composer(&store, cx, "the tree");
    assert!(has(cx, "review-pane"));
    // In a narrow window it has the conversation's place.
    cx.simulate_resize(size(px(800.), px(600.)));
    choose_tree_row(cx);
    press(cx, "escape");
    wait(cx, |cx| !has(cx, "review-pane"));
    types_in_composer(&store, cx, "the tree in a narrow window");
}

/// Clicks a row of the tree, which gives the tree the focus.
fn choose_tree_row(cx: &mut VisualTestContext) {
    wait(cx, |cx| shows(cx, "Session tree"));
    let row = cx.update(|window, cx| {
        window.render_frame(cx);
        let rows = window.find_all_by_role(Role::TreeItem);
        rows.iter().find(|row| row.visible()).unwrap().bounds().center()
    });
    cx.simulate_click(row, Default::default());
    cx.run_until_parked();
}

#[gpui::test]
fn escape_does_one_thing_at_a_time_and_stops_the_run_last(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review:abort"]);
    let (store, cx) = open_review(&harness, Tab::Tree, cx);
    let id = harness.conversations[0].id();
    cx.simulate_resize(size(px(1200.), px(900.)));
    cx.update(|window, cx| window.click("review-toggle", cx));
    type_text(cx, "Go");
    press(cx, "enter");
    run_until(&store, cx, is_running);
    let escape = |cx: &mut VisualTestContext, what: &str| {
        press(cx, "escape");
        // Dialogs go over a moment.
        wait(cx, |cx| !has(cx, "surface") && !has(cx, "command"));
        assert!(store.read_with(cx, |store, _| is_running(store)), "{what}");
    };

    for keys in ["cmd-p", "cmd-k c", "cmd-k h"] {
        press(cx, keys);
        wait(cx, has_dialog);
        press(cx, "cmd-k escape");
        assert!(has_dialog(cx) != (keys == "cmd-p"), "only the palette goes with the leader");
        if keys != "cmd-p" {
            escape(cx, keys);
        }
    }
    let title = store.read_with(cx, |store, _| store.overview().row(id).unwrap().title.to_string());
    choose_in_menu(cx, "Delete conversation");
    asks(cx, &format!("Delete {title}?"));
    escape(cx, "the question");
    cx.update(|window, cx| window.click("model-picker", cx));
    wait(cx, |cx| has(cx, "command"));
    escape(cx, "the model picker");
    type_text(cx, "/qui");
    wait(cx, |cx| shows(cx, "/quit"));
    press(cx, "escape");
    assert!(!shows(cx, "/quit") && store.read_with(cx, |store, _| is_running(store)));

    // Files clears its search, then gives the focus back. The tree gives it back.
    open_pane(&store, cx, Tab::Files);
    click(cx, "Files");
    type_text(cx, "note");
    press(cx, "escape");
    let query = |cx: &mut VisualTestContext| {
        cx.update(|window, _| window.find_by_label("Search files").value().unwrap_or_default().to_owned())
    };
    cx.update(|window, cx| window.render_frame(cx));
    assert_eq!(query(cx), "");
    press(cx, "escape");
    assert!(store.read_with(cx, |store, _| is_running(store)));
    types_in_composer(&store, cx, "the search");
    open_pane(&store, cx, Tab::Tree);
    choose_tree_row(cx);
    press(cx, "escape");
    assert!(store.read_with(cx, |store, _| is_running(store)));
    types_in_composer(&store, cx, "the tree");

    press(cx, "cmd-k escape");
    assert!(store.read_with(cx, |store, _| is_running(store)));
    press(cx, "escape");
    run_until(&store, cx, |store| !is_running(store));
}

// ---------------------------------------------------------------------------
// Going from one to another

#[gpui::test]
fn a_question_of_the_agent_can_be_left_and_a_dialog_cannot(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/dialogs.jsonl", "chat"]);
    let proxy = Proxy::new(&harness);
    let [asking, chat] = [0, 1].map(|ix| &harness.conversations[ix]);
    let beside = block_on(harness.api.open_agent(&asking.cwd)).unwrap();
    harness.wait_for(&beside.id, |s| s.agent.status == "ready");
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    let is_open =
        |cx: &mut VisualTestContext, id: &str| assert!(store.read_with(cx, |store, _| store.is_open(id)));
    select(&store, cx, asking.id());
    send_prompt(&store, cx, asking.id());
    dialog(cx, "Which environment?");
    let number = |cx: &mut VisualTestContext, id: &str| {
        format!("cmd-{}", numbered(&store, cx).iter().position(|other| other == id).unwrap() + 1)
    };
    let (to_chat, to_asking) = (number(cx, chat.id()), number(cx, asking.id()));
    press(cx, &to_chat);
    is_open(cx, chat.id());
    press(cx, &to_asking);
    dialog(cx, "Which environment?");
    for key in ["cmd-k ]", "cmd-k ["] {
        press(cx, key);
        is_open(cx, &beside.id);
        press(cx, key);
        is_open(cx, asking.id());
        dialog(cx, "Which environment?");
    }
    press(cx, "cmd-k c");
    wait(cx, has_dialog);
    press(cx, &format!("{to_chat} cmd-k ]"));
    is_open(cx, asking.id());
    press(cx, "escape");
    wait(cx, |cx| !has(cx, "surface"));
    // It has the focus again, and got none of it.
    dialog(cx, "Which environment?");
    assert!(proxy.answers().is_empty());
    press(cx, "2");
    wait(cx, |_| proxy.answers().len() == 1);
}

#[gpui::test]
fn the_sidebar_gives_its_room_to_the_pane_in_a_narrow_window(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let (store, cx) = open_review(&harness, Tab::Changes, cx);
    cx.simulate_resize(size(px(800.), px(600.)));
    let pane = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.try_find("review-pane").map(|pane| f32::from(pane.bounds().size.width))
        })
    };
    assert_eq!(pane(cx), Some(520.));
    press(cx, "cmd-b");
    assert_eq!((pane(cx), shows(cx, "Message")), (Some(748.), false));
    cx.simulate_resize(size(px(1200.), px(800.)));
    assert_eq!((pane(cx), shows(cx, "Message")), (Some(574.), true));
    cx.simulate_resize(size(px(800.), px(600.)));
    press(cx, "cmd-b");
    assert_eq!(pane(cx), Some(520.));
    click(cx, "Close pane");
    assert_eq!(pane(cx), None);
    types_in_composer(&store, cx, "the pane");
}

#[gpui::test]
fn after_a_deletion_the_start_screen_takes_no_text_and_every_shortcut(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let [one, two] = [0, 1].map(|ix| &harness.conversations[ix]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, one.id());
    type_text(cx, "unsent");
    choose_in_menu(cx, "Delete conversation");
    confirm(cx, "Delete Question 1?");
    run_until(&store, cx, |store| store.conversation.is_none() && store.agents.len() == 1);
    asks_nothing(cx);
    run_until(&store, cx, Store::is_idle);
    assert!(store.read_with(cx, |store, _| store.closed.is_none()) && !one.has_file());
    wait(cx, |cx| !has(cx, "surface"));
    // Neither a text nor the keys of buttons do anything.
    type_text(cx, "lost");
    press(cx, "enter space escape");
    assert!(!has_dialog(cx) && store.read_with(cx, |store, _| store.conversation.is_none()));
    press(cx, "cmd-p");
    assert!(has_dialog(cx));
    press(cx, "escape");
    wait(cx, |cx| !has(cx, "surface"));
    press(cx, "cmd-1");
    run_until(&store, cx, |store| store.is_open(two.id()) && store.session().is_some());
    type_text(cx, "found");
    assert_eq!(draft_text(&store, cx), "found");
}

#[gpui::test]
fn tab_goes_on_after_what_had_the_focus_is_gone(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let [one, two] = [0, 1].map(|ix| &harness.conversations[ix]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    let focused = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            let elements = window.elements();
            let focused = elements.iter().rfind(|el| el.focused() == Some(true) && el.label().is_some());
            focused.map(|element| element.label().unwrap().to_owned())
        })
    };
    // The composer goes with its conversation.
    select(&store, cx, one.id());
    block_on(harness.api.close_agent(one.id())).unwrap();
    run_until(&store, cx, |store| store.closed.is_some());
    press(cx, "tab");
    assert_eq!(focused(cx).as_deref(), Some("Search"));

    // A conversation in the sidebar, on the start screen.
    while focused(cx).as_deref() != Some("Question 2, main, Idle") {
        press(cx, "tab");
    }
    block_on(harness.api.delete_session(&two.session_file)).unwrap();
    run_until(&store, cx, |store| store.agents.is_empty());
    press(cx, "tab");
    assert_eq!(focused(cx).as_deref(), Some("Search"));
}

#[gpui::test]
fn one_closed_elsewhere_is_reopened_and_typed_in(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let one = &harness.conversations[0];
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, one.id());
    // Also while it is asked about.
    click(cx, "Delete Question 1 (p-1)");
    asks(cx, "Delete Question 1?");
    block_on(harness.api.close_agent(one.id())).unwrap();
    run_until(&store, cx, |store| store.closed.is_some());
    press(cx, "escape");
    asks_nothing(cx);
    wait(cx, |cx| !has(cx, "surface"));
    type_text(cx, "lost");
    press(cx, "escape");
    click(cx, "Reopen");
    let file = Some(&one.session_file);
    run_until(&store, cx, |store| store.session().is_some_and(|s| s.agent.session_file.as_ref() == file));
    run_until(&store, cx, |store| store.session().is_some_and(|session| session.is_ready()));
    types_in_composer(&store, cx, "reopening");
    assert_eq!(draft_text(&store, cx), "x");
}

#[gpui::test]
fn the_pickers_worktree_opens_ready_to_type_in(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, harness.titled("Plan the release").id());
    press(cx, "cmd-k c");
    click_in_dialog(cx, "New worktree in p-1");
    wait(cx, |cx| shows(cx, "Create worktree"));
    type_text(cx, "new");
    // One at a time closes.
    press(cx, "escape");
    wait(cx, |cx| !shows(cx, "Create worktree"));
    assert!(has_dialog(cx));
    // The projects have the focus again.
    type_text(cx, "docs");
    wait(cx, |cx| in_dialogs(cx, "p-1/main").is_empty() && !in_dialogs(cx, "p-1/docs").is_empty());
    click_in_dialog(cx, "New worktree in p-1");
    wait(cx, |cx| shows(cx, "Create worktree"));
    type_text(cx, "new");
    press(cx, "enter");
    let made = format!("{}/new", harness.titled("Set up the repository").cwd);
    run_until(&store, cx, |store| store.session().is_some_and(|s| s.is_ready() && s.agent.cwd == made));
    wait(cx, |cx| !has(cx, "surface"));
    types_in_composer(&store, cx, "the picker");
}

// ---------------------------------------------------------------------------
// Names

/// Whether every text and name in the window shows what is in it.
#[track_caller]
fn nothing_hides(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        let hides = |text: &str| assert!(!text.contains(['\u{202e}', '\u{200b}']), "{text:?}");
        texts(window).iter().for_each(|text| hides(text.text()));
        snapshots(window).iter().filter_map(|element| element.label()).for_each(hides);
    });
}

#[gpui::test]
fn a_name_that_poses_as_another_is_seen_through_everywhere(cx: &mut TestAppContext) {
    let recording = Recording::named("safe\u{202e}gnp.\u{200b}exe");
    let harness = Harness::start(&[recording.path(), "chat"]);
    let id = harness.conversations[0].id();
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, id);
    let shown = "safe\\u{202e}gnp.\\u{200b}exe";
    wait(cx, |cx| shows(cx, &format!("{shown}, main · p-1, Idle")));
    assert!(shows(cx, &format!("{shown}, main, Idle")));
    press(cx, "cmd-p");
    wait(cx, |cx| !in_dialogs(cx, &format!("{shown}, main · p-1, Idle")).is_empty());
    nothing_hides(cx);
    press(cx, "escape");
    wait(cx, |cx| !has(cx, "surface"));

    click(cx, &format!("Delete {shown} (p-1)"));
    asks(cx, &format!("Delete {shown}?"));
    nothing_hides(cx);
    press(cx, "escape");
    asks_nothing(cx);
    choose_in_menu(cx, "Delete conversation");
    asks(cx, &format!("Delete {shown}?"));
    nothing_hides(cx);
    press(cx, "escape");
    asks_nothing(cx);
    wait(cx, |cx| !has(cx, "surface"));
    type_text(cx, "unsent");
    choose_in_menu(cx, "Close conversation");
    asks(cx, &format!("Close {shown}?"));
    nothing_hides(cx);
    press(cx, "escape");
    asks_nothing(cx);

    press(cx, "cmd-b");
    let number = numbered(&store, cx).iter().position(|other| other == id).unwrap() + 1;
    assert!(shows(cx, &format!("{number} {shown} (p-1), Idle")));
    nothing_hides(cx);
}

// ---------------------------------------------------------------------------
// What is drawn

#[gpui::test]
fn a_streamed_word_renders_no_list_strip_or_pane(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:17", "long-stream@20", "long-stream@20", "long-stream@20"]);
    let proxy = Proxy::new(&harness);
    let [open, one, two] = [17, 18, 19].map(|ix| harness.conversations[ix].id());
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    harness.wait_for(open, |s| s.git_status.status().is_some());
    select(&store, cx, open);
    open_pane(&store, cx, Tab::Tree);
    // Another one's words don't get here. What does is that it runs, and then that it is done.
    for other in [one, two] {
        press(cx, "cmd-b");
        let changes = count_events::<crate::store::OverviewChanged>(&store, cx);
        let before = [SIDEBAR.get(), REVIEW.get()];
        let start = harness.snapshot(other).seq;
        // Until the run is over, however soon that is.
        proxy.stall_after(Some("\"isStreaming\":true"));
        send_prompt(&store, cx, other);
        run_until(&store, cx, |store| store.agents[other].is_streaming);
        harness.wait_for(other, |s| s.seq > start && !s.agent.is_streaming);
        proxy.stall_after(None);
        run_until(&store, cx, |store| !store.agents[other].is_streaming);
        let words = harness.snapshot(other).seq - start;
        let renders = SIDEBAR.get() - before[0];
        assert!(renders <= changes.get() && renders <= 8 && words > 50, "{renders} for {words}");
        assert_eq!(REVIEW.get(), before[1]);
    }

    proxy.stall_after(Some("\"text_delta\""));
    send_prompt(&store, cx, open);
    let seq = |store: &Store| store.session().unwrap().seq;
    let next_word = |cx: &mut VisualTestContext| {
        let shown = store.read_with(cx, |store, _| seq(store));
        proxy.let_through();
        run_until(&store, cx, |store| seq(store) > shown);
    };
    run_until(&store, cx, |store| store.session().unwrap().live.streaming.is_some());
    for is_strip in [false, true] {
        if is_strip {
            press(cx, "cmd-b");
        }
        // The first text that comes into the window draws all of it.
        next_word(cx);
        next_word(cx);
        let before = [SIDEBAR.get(), SIDEBAR_ROWS.get(), REVIEW.get(), TREE.get()];
        for _ in 0..10 {
            next_word(cx);
        }
        assert_eq!([SIDEBAR.get(), SIDEBAR_ROWS.get(), REVIEW.get(), TREE.get()], before, "{is_strip}");
    }
    proxy.stall_after(None);
}
