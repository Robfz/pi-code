//! What is on its way out: nothing is opened or started in a worktree while it is removed, nor in a conversation
//! while it is closed or deleted.

use gpui_kit::{px, size};
use pi_code_client::overview::Row;

use super::navigation::has;
use super::proxy::Proxy;
use super::sessions::{click, click_in_dialog, has_dialog};
use super::*;
use crate::commands::{self, Command};

/// Whether the elements named so are all off. The sidebar's rows, unlike dialogs, have several of a name.
#[track_caller]
fn is_off(cx: &mut VisualTestContext, label: &str) -> bool {
    wait(cx, |cx| shows(cx, label));
    let off: Vec<bool> = cx.update(|window, _| {
        window.find_all_by_label(label).iter().map(|element| element.disabled() == Some(true)).collect()
    });
    assert!(off.iter().all(|is_off| *is_off == off[0]), "{label}: {off:?}");
    off[0]
}

fn row(store: &Store, key: &str) -> Row {
    Row::clone(store.overview().row(key).expect(key))
}

fn opened(proxy: &Proxy) -> Vec<String> {
    ["POST /api/agents {", "/restart", "POST /api/worktrees"].iter().flat_map(|t| proxy.requests(t)).collect()
}

/// Nothing is on screen nor on its way there.
fn is_still(store: &Store) -> bool {
    store.conversation.is_none() && store.opening().is_none()
}

#[gpui::test]
fn nothing_opens_or_starts_in_a_worktree_being_removed(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let proxy = Proxy::new(&harness);
    let [main, fix] = ["Plan the release", "Fix the parser"].map(|title| harness.titled(title));
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(1300.)));
    proxy.hold(Some("DELETE"));
    drop(store.update(cx, |store, cx| store.remove_worktree(&fix.cwd, false, cx)).unwrap());

    store.update(cx, |store, cx| {
        store.open_row(&row(store, fix.id()), cx);
        store.select(fix.id().to_owned(), cx);
        store.open_folder(&fix.cwd, cx);
        store.start_in(&fix.cwd, cx);
        store.start_in(&format!("{}/src", fix.cwd), cx);
        assert!(is_still(store));
        // A folder that only begins like it isn't in it.
        assert!(!store.is_being_removed(&format!("{}-2", fix.cwd)));
    });
    let its = [
        "Fix the parser, fix-parser · p-1, Idle",
        "Fix the parser, fix-parser, Idle",
        "p-1/fix-parser",
        "New conversation in p-1/fix-parser",
    ];
    let others = ["Plan the release, main, Idle", "p-1/main", "p-1/docs", "New conversation in p-1/docs"];
    for label in its {
        assert!(is_off(cx, label), "{label}");
        click(cx, label);
    }
    for label in others {
        assert!(!is_off(cx, label), "{label}");
    }

    // The keys pass it by, and the palette and the picker have it off.
    let number = store.read_with(cx, |store, _| {
        store.overview().running.iter().position(|listed| *listed.row.key == *fix.id()).unwrap() as u8 + 1
    });
    cx.update(|window, cx| {
        assert!(!commands::is_available(Command::GoToConversation(number), cx));
        commands::run(Command::GoToConversation(number), window, cx);
    });
    press(cx, "cmd-p");
    type_text(cx, "fix parser");
    assert!(is_off(cx, "Fix the parser, fix-parser · p-1/fix-parser, Idle"));
    press(cx, "enter down enter escape");
    wait(cx, |cx| !has(cx, "surface"));
    press(cx, "cmd-k c");
    click_in_dialog(cx, "p-1/fix-parser");
    type_text(cx, &fix.cwd);
    press(cx, "enter");
    wait(cx, |cx| shows(cx, "This worktree is being removed."));
    // Nor is one made in its place.
    press(cx, "cmd-a backspace");
    click_in_dialog(cx, "New worktree in p-1");
    wait(cx, |cx| shows(cx, "Create worktree"));
    type_text(cx, "fix-parser");
    press(cx, "enter");
    wait(cx, |cx| shows(cx, "A worktree with this name is being removed."));
    press(cx, "escape");
    wait(cx, |cx| !shows(cx, "Create worktree"));
    press(cx, "escape");
    wait(cx, |cx| !has(cx, "surface"));

    press(cx, "cmd-b");
    let strip = format!("{number} Fix the parser (p-1/fix-parser), Idle");
    assert!(is_off(cx, &strip));
    click(cx, &strip);
    assert!(store.read_with(cx, |store, _| is_still(store)) && !has_dialog(cx));
    assert!(opened(&proxy).is_empty(), "{:?}", opened(&proxy));

    // One that fails leaves it as it was.
    proxy.fail(Some("DELETE"));
    proxy.hold(None);
    run_until(&store, cx, Store::is_idle);
    assert!(!is_off(cx, &strip));
    click(cx, &strip);
    assert!(store.read_with(cx, |store, _| store.is_open(fix.id()) && !store.is_open(main.id())));
}

/// Whether each of these can be picked in the session menu.
fn are_on<const N: usize>(cx: &mut VisualTestContext, items: [&str; N]) -> [bool; N] {
    cx.update(|window, cx| window.click("session-menu", cx));
    wait(cx, |cx| has(cx, "popup-menu"));
    let are_on = cx.update(|window, _| {
        items.map(|item| window.within("popup-menu").find_by_label(item).disabled() != Some(true))
    });
    press(cx, "escape");
    wait(cx, |cx| !has(cx, "popup-menu"));
    are_on
}

#[gpui::test]
fn the_menu_deletes_a_conversation_once(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let proxy = Proxy::new(&harness);
    let id = harness.conversations[0].id();
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    select(&store, cx, id);
    let items = ["Delete conversation", "Close conversation"];
    assert_eq!(are_on(cx, items), [true; 2]);
    // Refused at the end, so that it is still there.
    proxy.fail(Some("DELETE"));
    proxy.hold(Some("DELETE"));
    store.update(cx, |store, cx| drop(store.delete(&store.delete_target(&row(store, id)).unwrap(), cx)));
    assert_eq!(are_on(cx, items), [false; 2]);
    proxy.hold(None);
    run_until(&store, cx, Store::is_idle);
    assert_eq!(are_on(cx, items), [true; 2]);
}

#[gpui::test]
fn the_menu_starts_nothing_in_a_worktree_being_removed(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let proxy = Proxy::new(&harness);
    let fix = harness.titled("Fix the parser");
    drop(harness.api.prompt(fix.id(), "crash", &[], None));
    harness.wait_for(fix.id(), |s| s.agent.status == "exited");
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    select(&store, cx, fix.id());
    let is_on = |cx: &mut VisualTestContext| {
        let [start, restart] = are_on(cx, ["New conversation in this folder", "Restart"]);
        [start, restart, cx.update(|window, _| window.find("restart").disabled() != Some(true))]
    };
    assert_eq!(is_on(cx), [true; 3]);
    proxy.hold(Some("DELETE"));
    drop(store.update(cx, |store, cx| store.remove_worktree(&fix.cwd, false, cx)).unwrap());
    assert_eq!(is_on(cx), [false; 3]);
    proxy.hold(None);
    run_until(&store, cx, Store::is_idle);
}

#[gpui::test]
fn a_conversation_being_deleted_isnt_opened(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout", "chat:2"]);
    let proxy = Proxy::new(&harness);
    let [fix, docs] = ["Fix the parser", "Write the docs"].map(|title| harness.titled(title));
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(1300.)));
    proxy.hold(Some("DELETE"));
    store.update(cx, |store, cx| {
        for key in [fix.id(), &docs.session_file] {
            let target = store.delete_target(&row(store, key)).unwrap();
            drop(store.delete(&target, cx));
            store.open_row(&row(store, key), cx);
        }
        store.select(fix.id().to_owned(), cx);
        store.open_folder(&docs.cwd, cx);
        assert!(is_still(store));
    });
    for label in ["Fix the parser, fix-parser, Idle", "Write the docs, docs, Closed", "p-1/docs"] {
        assert!(is_off(cx, label), "{label}");
        click(cx, label);
    }
    press(cx, "cmd-p");
    type_text(cx, "docs");
    assert!(is_off(cx, "Write the docs, docs · p-1/docs, Closed"));
    press(cx, "enter down enter escape");
    wait(cx, |cx| !has(cx, "surface"));
    assert!(store.read_with(cx, |store, _| is_still(store)) && opened(&proxy).is_empty());
    // Its folder stays, and takes others.
    assert!(!is_off(cx, "New conversation in p-1/docs"));
    click(cx, "New conversation in p-1/docs");
    run_until(&store, cx, |store| store.session().is_some_and(|s| s.agent.cwd == docs.cwd));
    proxy.hold(None);
    run_until(&store, cx, Store::is_idle);
}

#[gpui::test]
fn stepping_passes_by_one_being_closed(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:3"]);
    let proxy = Proxy::new(&harness);
    let ids = [0, 1, 2].map(|ix| harness.conversations[ix].id());
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    select(&store, cx, ids[0]);
    proxy.hold(Some("DELETE"));
    drop(store.update(cx, |store, cx| store.close(ids[1], cx)));
    press(cx, "cmd-k ]");
    assert!(store.read_with(cx, |store, _| store.is_open(ids[2])));
    proxy.hold(None);
    run_until(&store, cx, Store::is_idle);
}

#[gpui::test]
fn the_session_being_deleted_isnt_reopened(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let proxy = Proxy::new(&harness);
    let chat = &harness.conversations[0];
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    select(&store, cx, chat.id());
    drop(harness.api.close_agent(chat.id()));
    run_until(&store, cx, |store| store.closed.is_some() && store.can_reopen());
    proxy.hold(Some("DELETE"));
    store.update(cx, |store, cx| {
        let target = store.delete_target(&row(store, &chat.session_file)).unwrap();
        drop(store.delete(&target, cx));
        assert!(!store.can_reopen());
        store.reopen(cx);
        assert!(store.opening().is_none());
    });
    proxy.hold(None);
    run_until(&store, cx, Store::is_idle);
}
