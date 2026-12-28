//! The list as it is drawn, clicked, scrolled and reached with the keyboard.

use std::collections::HashSet;

use futures_lite::future::block_on;
use gpui_kit::base::test_support::ElementSnapshot;
use gpui_kit::test::TestEventExt as _;
use gpui_kit::{MouseButton, PlatformInput, Role, ScrollDelta, ScrollEvent, point, px, size};
use pi_code_client::protocol::SidebarPatch;

use super::super::delete::{asks, asks_nothing};
use super::super::sessions::{click, has_dialog, rows};
use super::*;
use crate::views::HEADER_HEIGHT;
use crate::views::clock::{AHEAD, now_ms};
use crate::views::renders::{SIDEBAR, SIDEBAR_ROWS};

/// The headings, labels and conversations drawn, from top to bottom.
fn elements(cx: &mut VisualTestContext) -> Vec<ElementSnapshot> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        let is_item = |element: &ElementSnapshot| {
            element.role() == Some(Role::Heading)
                || element
                    .path()
                    .last()
                    .is_some_and(|id| ["open", "toggle", "label"].contains(&&*id.to_string()))
        };
        window.within("conversations").elements().into_iter().filter(is_item).collect()
    })
}

fn labels(cx: &mut VisualTestContext) -> Vec<String> {
    elements(cx).iter().map(|element| element.label().unwrap_or_default().to_owned()).collect()
}

/// Where the first element with the name is.
#[track_caller]
fn place(cx: &mut VisualTestContext, label: &str) -> Point<Pixels> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.find_all_by_label(label).first().expect(label).bounds().center()
    })
}

fn press_mouse(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.update(|window, cx| {
        window.pointer_move(at, None, cx);
        window.pointer_down(at, MouseButton::Left, cx);
    });
}

fn release_mouse(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.pointer_up(at, MouseButton::Left, cx);
    });
    cx.run_until_parked();
}

fn scroll(cx: &mut VisualTestContext, distance: f32) {
    cx.update(|window, cx| {
        let (position, delta) = (point(px(100.), px(300.)), point(px(0.), px(distance)));
        let event = ScrollEvent { position, delta: ScrollDelta::Pixels(delta), ..Default::default() };
        window.dispatch_event(PlatformInput::Scroll(event), cx);
        window.render_frame(cx);
    });
}

/// A window with room for some ten conversations, once every one of them is listed.
fn open_small<'a>(
    harness: &Harness,
    cx: &'a mut TestAppContext,
) -> (Entity<Store>, &'a mut VisualTestContext) {
    let (store, cx) = open_listed(harness.api.clone(), cx);
    run_until(&store, cx, |store| {
        harness.conversations.iter().all(|c| store.sessions.contains_key(&c.session_file))
    });
    cx.simulate_resize(size(px(1200.), px(700.)));
    (store, cx)
}

/// Sends a prompt, which puts the conversation at the top.
#[track_caller]
fn prompt(store: &Entity<Store>, cx: &mut VisualTestContext, id: &str) {
    let recency = |store: &Store| store.overview().row(id).unwrap().recency;
    let before = store.read_with(cx, |store, _| recency(store));
    send_prompt(store, cx, id);
    run_until(store, cx, |store| {
        let first = store.overview().active.first().map(|listed| listed.row.key.to_string());
        recency(store) > before && first.as_deref() == Some(id) && !store.agents[id].is_streaming
    });
}

#[gpui::test]
fn conversations_are_in_their_groups_and_those_that_run_are_first(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let (_, cx) = open_listed(harness.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(1200.)));
    let expected = [
        "Plan the release, main · p-1, Idle",
        "Fix the parser, fix-parser · p-1, Idle",
        "p-1",
        "Set up the repository, Closed",
        "p-1/main",
        "Plan the release, main, Idle",
        "p-1/fix-parser",
        "Fix the parser, fix-parser, Idle",
        "p-1/docs",
        "Write the docs, docs, Closed",
        "p-1/gone, missing",
        "Try another cache, gone, Closed",
    ];
    wait(cx, |cx| labels(cx) == expected);
    assert!(shows(cx, "Active"));
    // Only worktrees can be removed, and nothing starts in one that is gone.
    let has = |cx: &mut VisualTestContext, action: &str| {
        ["main", "docs", "gone"].map(|name| shows(cx, &format!("{action} p-1/{name}")))
    };
    assert_eq!(has(cx, "New conversation in"), [true, true, false]);
    assert_eq!(has(cx, "Remove worktree"), [false, true, true]);
    assert!(shows(cx, "Pin p-1") && shows(cx, "New worktree in p-1"));
    assert!(!shows(cx, "New conversation in p-1"));
}

#[gpui::test]
fn the_heading_of_what_is_at_the_top_is_beside_the_buttons(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:16"]);
    let (store, cx) = open_small(&harness, cx);
    for conversation in &harness.conversations[..8] {
        drop(harness.api.prompt(conversation.id(), "fail", &[], None));
    }
    run_until(&store, cx, |store| {
        let overview = store.overview();
        overview.needs_you.len() == 8 && overview.active.len() == 8
    });
    // The headings, those in the list too, that are level with the button.
    let beside = |cx: &mut VisualTestContext| -> Vec<(String, f32)> {
        let search = place(cx, "Search").y;
        cx.update(|window, _| {
            let headings = window.find_all_by_role(Role::Heading).into_iter();
            let headings = headings.filter(|heading| heading.bounds().center().y == search);
            headings.map(|h| (h.label().unwrap().to_owned(), h.bounds().left().into())).collect()
        })
    };
    let is = |heading: &str| vec![(heading.to_owned(), 84.)];
    assert_eq!(beside(cx), is("Needs you"));
    assert!(!labels(cx).contains(&"Needs you".to_owned()), "it isn't in the list as well");

    // Eight conversations of 56 px, a heading of 48, and eight more.
    for (distance, heading) in [(-440., "Needs you"), (-50., "Needs you"), (-10., "Active")] {
        scroll(cx, distance);
        assert_eq!(beside(cx), is(heading), "{distance}");
    }
    scroll(cx, -5000.);
    assert_eq!(beside(cx), [], "a group has its label in the list");
    scroll(cx, 5000.);
    assert_eq!(beside(cx), is("Needs you"));

    // Without the window's buttons, it is over the titles.
    cx.update(|window, _| window.toggle_fullscreen());
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    assert_eq!(beside(cx), [("Needs you".to_owned(), 44.)]);
}

#[gpui::test]
fn labels_collapse_and_pin_for_every_client(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dot-worktrees", "chat:2"]);
    let proxy = Proxy::new(&harness);
    let repo = harness.conversations[0].cwd.as_str();
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    let known = || block_on(harness.api.patch_sidebar(&SidebarPatch::default())).unwrap();
    let is_closed = |cx: &mut VisualTestContext| !shows(cx, "p-1/fix-parser");
    let groups = |store: &Store| -> Vec<_> {
        store.overview().groups.iter().map(|group| group.label.to_string()).collect()
    };
    wait(cx, |cx| shows(cx, "p-1/fix-parser"));

    click(cx, "p-1");
    assert!(is_closed(cx));
    run_until(&store, cx, |_| known().collapsed == [repo]);
    // Another client opens it.
    block_on(harness.api.patch_sidebar(&SidebarPatch::collapse(repo, false))).unwrap();
    wait(cx, |cx| !is_closed(cx));

    // A refusal leaves it as it was.
    let failures = count_events::<Failed>(&store, cx);
    proxy.fail(Some("PATCH"));
    click(cx, "p-1");
    assert!(is_closed(cx));
    run_until(&store, cx, |_| failures.get() == 1);
    assert!(!is_closed(cx));
    proxy.fail(None);

    // Pinned, it is ahead of the folder that was prompted last.
    send_prompt(&store, cx, harness.conversations[2].id());
    run_until(&store, cx, |store| groups(store) == ["p-2", "p-1"]);
    click(cx, "Pin p-1");
    assert_eq!(store.read_with(cx, |store, _| groups(store)), ["p-1", "p-2"]);
    run_until(&store, cx, |_| known().pinned == [repo]);
    click(cx, "Pin p-1");
    run_until(&store, cx, |_| known().pinned.is_empty());
    assert_eq!(store.read_with(cx, |store, _| groups(store)), ["p-2", "p-1"]);
}

#[gpui::test]
fn the_open_conversation_is_marked_wherever_it_is(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:2"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    let marked = |cx: &mut VisualTestContext| -> Vec<String> {
        let marked = elements(cx).into_iter().filter(|element| element.selected() == Some(true));
        marked.map(|element| element.label().unwrap().to_owned()).collect()
    };
    wait(cx, |cx| rows(cx).len() == 4);
    assert!(marked(cx).is_empty());
    click(cx, "Question 2, main · p-1, Idle");
    run_until(&store, cx, |store| store.session().is_some());
    assert!(store.read_with(cx, |store, _| store.is_open(harness.conversations[1].id())));
    assert_eq!(marked(cx), ["Question 2, main · p-1, Idle", "Question 2, main, Idle"]);
}

#[gpui::test]
fn what_is_being_opened_works_and_starts_nothing_else(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(1200.)));
    let is_off = |cx: &mut VisualTestContext, label: &str| {
        cx.update(|window, _| window.find_by_label(label).disabled() == Some(true))
    };
    proxy.hold(Some("POST /api/agents {"));
    click(cx, "New conversation in p-1/docs");
    wait(cx, |cx| is_off(cx, "New conversation in p-1/main"));
    wait(cx, |_| proxy.requests("POST /api/agents {").len() == 1);
    proxy.hold(None);
    let docs = &harness.titled("Write the docs").cwd;
    run_until(&store, cx, |store| store.session().is_some_and(|s| s.is_ready() && s.agent.cwd == *docs));
    assert!(!is_off(cx, "New conversation in p-1/main"));

    // A checkout opens its latest conversation, which is on screen in this one.
    click(cx, "p-1/fix-parser");
    let fix = harness.titled("Fix the parser").id();
    run_until(&store, cx, |store| store.is_open(fix) && store.session().is_some());
    proxy.hold(Some("POST /api/agents {"));
    click(cx, "Write the docs, docs, Closed");
    wait(cx, |cx| shows(cx, "Write the docs, docs, Working"));
    proxy.hold(None);
    run_until(&store, cx, |store| store.session().is_some_and(|s| s.agent.cwd == *docs));
}

#[gpui::test]
fn a_click_asks_about_what_it_was_on(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(1200.)));
    // The same conversation in both places, by the label of where it is, and one that can't be opened.
    let expected = [
        ("Delete Fix the parser (p-1)", "Fix the parser"),
        ("Delete Fix the parser (p-1/fix-parser)", "Fix the parser"),
        ("Delete Write the docs (p-1/docs)", "Write the docs"),
        ("Delete Try another cache (p-1/gone)", "Try another cache"),
    ];
    for (label, title) in expected {
        click(cx, label);
        asks(cx, &format!("Delete {title}?"));
        press(cx, "escape");
        asks_nothing(cx);
    }
    click(cx, "Remove worktree p-1/gone");
    asks(cx, "Remove gone?");
    press(cx, "escape");
    asks_nothing(cx);
    click(cx, "New worktree in p-1");
    wait(cx, |cx| shows(cx, "Create worktree"));
    press(cx, "escape");
    wait(cx, |cx| !shows(cx, "Create worktree"));
    // None of it opened or started anything.
    assert!(store.read_with(cx, |store, _| store.conversation.is_none() && store.opening().is_none()));

    click(cx, "Try another cache, gone, Closed");
    assert!(store.read_with(cx, |store, _| store.opening().is_none()));
}

#[gpui::test]
fn what_is_on_its_way_out_is_not_asked_about_again(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(1200.)));
    wait(cx, |cx| rows(cx).len() == 7);
    let are_off = |cx: &mut VisualTestContext, labels: &[&str]| -> Vec<bool> {
        cx.update(|window, cx| {
            window.render_frame(cx);
            let is_off = |label: &&str| window.find_by_label(label).disabled() == Some(true);
            labels.iter().map(is_off).collect()
        })
    };
    let deletes = [
        "Delete Fix the parser (p-1)",
        "Delete Fix the parser (p-1/fix-parser)",
        "Delete Write the docs (p-1/docs)",
    ];
    proxy.hold(Some("DELETE"));
    let fix = row(&store, cx, "Fix the parser");
    drop(store.update(cx, |store, cx| store.delete(&store.delete_target(&fix).unwrap(), cx)));
    assert_eq!(are_off(cx, &deletes), [true, true, false]);

    // One worktree at a time is removed.
    let removes = ["Remove worktree p-1/docs", "Remove worktree p-1/gone"];
    assert_eq!(are_off(cx, &removes), [false, false]);
    let docs = &harness.titled("Write the docs").cwd;
    drop(store.update(cx, |store, cx| store.remove_worktree(docs, false, cx)));
    assert_eq!(are_off(cx, &removes), [true, true]);
    for label in deletes.iter().take(2).chain(&removes) {
        click(cx, label);
    }
    assert!(!has_dialog(cx));
    proxy.hold(None);
    // It has changes, so it stays.
    run_until(&store, cx, |store| store.removing().is_none() && store.agents.len() == 1);
    assert_eq!(are_off(cx, &removes), [false, false]);
}

#[gpui::test]
fn a_click_whose_row_moves_does_nothing_to_the_one_that_came(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:3"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(1800.)));
    let at_top =
        |cx: &mut VisualTestContext, chat: usize| prompt(&store, cx, harness.conversations[chat].id());
    let nothing_happened = |cx: &mut VisualTestContext| {
        assert!(store.read_with(cx, |store, _| store.conversation.is_none() && store.opening().is_none()));
        assert!(!has_dialog(cx));
        assert!(proxy.requests("PATCH").is_empty() && proxy.requests("DELETE").is_empty());
    };
    at_top(cx, 0);

    // The first row gives way to another before the button is released.
    let is_first = |cx: &mut VisualTestContext, title: &str| rows(cx)[0].starts_with(title);
    wait(cx, |cx| is_first(cx, "Question 1"));
    let first = cx.update(|window, _| window.find_all_by_role(Role::ListItem)[0].bounds().center());
    press_mouse(cx, first);
    at_top(cx, 1);
    assert!(is_first(cx, "Question 2"));
    release_mouse(cx, first);
    nothing_happened(cx);

    let delete = place(cx, "Delete Question 2 (p-1)");
    press_mouse(cx, delete);
    at_top(cx, 2);
    assert_eq!(place(cx, "Delete Question 3 (p-1)"), delete);
    release_mouse(cx, delete);
    nothing_happened(cx);
}

#[gpui::test]
fn a_click_whose_label_moves_pins_and_starts_nothing(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dot-worktrees", "layout"]);
    let proxy = Proxy::new(&harness);
    let [beside, within] =
        ["Plan the release", "Set up the repository"].map(|title| &harness.titled(title).cwd);
    let patch = |patch| block_on(harness.api.patch_sidebar(&patch)).unwrap();
    for repo in [beside, within] {
        patch(SidebarPatch::collapse(repo, true));
    }
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    // The one prompted last is above, until another client pins the other.
    let is_above =
        |cx: &mut VisualTestContext, label: &str, other: &str| place(cx, label).y < place(cx, other).y;
    for action in ["Pin", "New worktree in"] {
        let [first, second] = ["p-2", "p-1"].map(|label| format!("{action} {label}"));
        wait(cx, |cx| is_above(cx, &first, &second));
        let at = place(cx, &first);
        press_mouse(cx, at);
        patch(SidebarPatch::pin(beside, true));
        wait(cx, |cx| is_above(cx, &second, &first));
        assert_eq!(place(cx, &second), at);
        release_mouse(cx, at);
        patch(SidebarPatch::pin(beside, false));
    }
    assert!(proxy.requests("PATCH").is_empty() && !has_dialog(cx));
    assert!(store.read_with(cx, |store, _| store.opening().is_none()));
}

/// The first conversation that is whole in sight below the top, and how far down.
fn first_in_sight(cx: &mut VisualTestContext) -> (String, Pixels) {
    let row = elements(cx)
        .into_iter()
        .find(|row| row.role() == Some(Role::ListItem) && row.bounds().top() >= HEADER_HEIGHT);
    let row = row.expect("a conversation is in sight");
    (row.label().unwrap().to_owned(), row.bounds().top())
}

/// Scrolls down until it is the first conversation in sight.
fn scroll_to(cx: &mut VisualTestContext, label: &str) {
    while first_in_sight(cx).0 != label {
        scroll(cx, -28.);
    }
}

#[gpui::test]
fn what_is_in_sight_stays_there(cx: &mut TestAppContext) {
    let harness = Harness::start(&["past-session:100", "chat:3"]);
    let (store, cx) = open_small(&harness, cx);
    let chat = |ix: usize| harness.conversations[100 + ix].id();
    wait(cx, |cx| rows(cx).len() > 5);
    let first = |cx: &mut VisualTestContext| rows(cx)[0].clone();

    // At the top, what comes first is to be seen, also under another heading.
    prompt(&store, cx, chat(2));
    assert!(first(cx).starts_with("Question 3, main · p-2"), "{}", first(cx));
    drop(harness.api.prompt(chat(2), "fail", &[], None));
    run_until(&store, cx, |store| store.overview().needs_you.len() == 1);
    assert_eq!(first_in_sight(cx).0, "Question 3, p-2, Failed");

    for _ in 0..3 {
        scroll(cx, -300.);
    }
    let seen = first_in_sight(cx);
    // Above it, one moves and others go and come.
    prompt(&store, cx, chat(1));
    assert_eq!(first_in_sight(cx), seen);
    let count = |store: &Store| store.sessions.len();
    let before = store.read_with(cx, |store, _| count(store));
    block_on(harness.api.close_agent(chat(0))).unwrap();
    run_until(&store, cx, |store| !store.agents.contains_key(chat(0)));
    assert_eq!(first_in_sight(cx), seen);
    block_on(harness.api.delete_session(&harness.conversations[100].session_file)).unwrap();
    run_until(&store, cx, |store| count(store) == before - 1);
    assert_eq!(first_in_sight(cx), seen);
    block_on(harness.api.patch_sidebar(&SidebarPatch::collapse(&harness.conversations[100].cwd, true)))
        .unwrap();
    run_until(&store, cx, |store| !collapsed(store).is_empty());
    assert_eq!(first_in_sight(cx), seen);
    // Another place is where it is left, too.
    scroll(cx, -1000.);
    assert_ne!(first_in_sight(cx), seen);
}

#[gpui::test]
fn what_followed_comes_in_sight_when_all_that_was_there_goes(cx: &mut TestAppContext) {
    let harness = Harness::start(&["past-session:75"]);
    let (store, cx) = open_small(&harness, cx);
    wait(cx, |cx| rows(cx).len() > 5);
    // Within the second of three folders of 25.
    scroll_to(cx, "Question 30, Closed");
    let folder = &harness.conversations[30].cwd;
    block_on(harness.api.patch_sidebar(&SidebarPatch::collapse(folder, true))).unwrap();
    run_until(&store, cx, |store| !collapsed(store).is_empty());
    assert_eq!(first_in_sight(cx).0, "Question 51, Closed");
    assert!(!shows(cx, "p-1-2"));
}

#[gpui::test]
fn the_list_goes_to_a_conversation_opened_out_of_sight(cx: &mut TestAppContext) {
    let harness = Harness::start(&["past-session:60", "chat:12"]);
    let (store, cx) = open_small(&harness, cx);
    let id = |ix: usize| harness.conversations[60 + ix].id();
    wait(cx, |cx| rows(cx).len() > 5);
    let seen = first_in_sight(cx);
    select(&store, cx, id(1));
    assert_eq!(first_in_sight(cx), seen, "it is in sight");

    select(&store, cx, id(11));
    wait(cx, |cx| rows(cx).iter().any(|row| row == "Question 12, main, Idle"));
    let there = first_in_sight(cx);
    // From there on the list is the user's.
    for _ in 0..4 {
        scroll(cx, 600.);
    }
    assert_ne!(first_in_sight(cx), there);
    let here = first_in_sight(cx);
    block_on(harness.api.close_agent(id(5))).unwrap();
    run_until(&store, cx, |store| !store.agents.contains_key(id(5)));
    assert_eq!(first_in_sight(cx), here);
}

#[gpui::test]
fn only_what_is_in_sight_is_laid_out(cx: &mut TestAppContext) {
    let harness = Harness::start(&["past-session:500"]);
    let (store, cx) = open_small(&harness, cx);
    wait(cx, |cx| rows(cx).len() > 5);
    // Once also those a bit further down.
    let (drawn, draws) = (SIDEBAR_ROWS.get(), SIDEBAR.get());
    assert!(drawn < 60 * draws, "{drawn} in {draws}");
    let before = SIDEBAR_ROWS.get();
    let shown = Instant::now();
    block_on(harness.api.patch_sidebar(&SidebarPatch::collapse(&harness.conversations[499].cwd, true)))
        .unwrap();
    run_until(&store, cx, |store| collapsed(store).len() == 1);
    wait(cx, |_| true);
    assert!(SIDEBAR_ROWS.get() - before < 60, "{} in {:?}", SIDEBAR_ROWS.get() - before, shown.elapsed());
}

/// Lets a minute pass, and returns how often the sidebar was drawn for it.
fn pass_a_minute(cx: &mut VisualTestContext) -> usize {
    let before = SIDEBAR.get();
    AHEAD.set(AHEAD.get() + 60_000.);
    cx.executor().advance_clock(Duration::from_secs(60));
    cx.run_until_parked();
    SIDEBAR.get() - before
}

#[gpui::test]
fn the_times_are_drawn_when_one_in_sight_is_another(cx: &mut TestAppContext) {
    // A minute apart.
    let harness = Harness::start(&["past-session:60"]);
    let (store, cx) = open_small(&harness, cx);
    wait(cx, |cx| rows(cx).len() > 5);
    assert_eq!([pass_a_minute(cx), pass_a_minute(cx)], [1, 1]);

    // The first ones are of three hours ago, and the 30th comes to be of four, then the 29th.
    let first = store.read_with(cx, |store, _| store.overview().groups[0].folders[0].rows[0].recency.at);
    let age = |minutes: f64| AHEAD.set(AHEAD.get() + first as f64 + minutes * 60_000. - now_ms());
    age(3. * 60. + 0.1);
    cx.update(|window, cx| window.render_frame(cx));
    assert_eq!(pass_a_minute(cx), 0, "it is out of sight");
    scroll_to(cx, "Question 28, Closed");
    assert_eq!(pass_a_minute(cx), 1);
    // Nor are there times in the strip.
    store.update(cx, |store, cx| store.toggle_sidebar(cx));
    cx.run_until_parked();
    age(5.);
    assert_eq!(pass_a_minute(cx), 0);
}

/// The control in the list with the focus, and where it is.
fn focused(cx: &mut VisualTestContext) -> Option<(String, Bounds<Pixels>)> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        let mut elements = window.within("conversations").elements().into_iter();
        let is_control = |element: &ElementSnapshot| {
            element.focused() == Some(true) && element.label().is_some() && element.path().len() > 1
        };
        elements.rfind(is_control).map(|element| (element.label().unwrap().to_owned(), element.bounds()))
    })
}

#[gpui::test]
fn the_keyboard_gets_to_every_conversation(cx: &mut TestAppContext) {
    let harness = Harness::start(&["past-session:30"]);
    let (store, cx) = open_small(&harness, cx);
    wait(cx, |cx| rows(cx).len() > 5);
    // What has the focus is whole in sight, down to the end of the list and back.
    let mut go = |key: &str, end: &str| {
        let mut reached: Vec<String> = Vec::new();
        while reached.last().is_none_or(|label| label != end) {
            press(cx, key);
            let Some((label, bounds)) = focused(cx) else { continue };
            assert!(
                bounds.top() >= HEADER_HEIGHT && bounds.bottom() <= px(700. - 68.),
                "{label}: {bounds:?}"
            );
            reached.push(label);
            assert!(reached.len() < 100, "{reached:?}");
        }
        for ix in 1..=30 {
            assert!(reached.iter().any(|label| *label == format!("Question {ix}, Closed")), "{key} {ix}");
        }
    };
    go("tab", "Delete Question 30 (p-1-2)");
    go("shift-tab", "p-1");
    // Enter opens the one with the focus.
    while focused(cx).is_none_or(|(label, _)| !label.starts_with("Question 9, ")) {
        press(cx, "tab");
    }
    press(cx, "enter");
    let file = &harness.conversations[8].session_file;
    run_until(&store, cx, |store| {
        store.session().is_some_and(|s| s.agent.session_file.as_ref() == Some(file))
    });
}

#[gpui::test]
fn the_keyboard_gets_past_the_headings_wherever_they_are(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:16"]);
    let (store, cx) = open_small(&harness, cx);
    for conversation in &harness.conversations[..8] {
        drop(harness.api.prompt(conversation.id(), "fail", &[], None));
    }
    run_until(&store, cx, |store| {
        let overview = store.overview();
        overview.needs_you.len() == 8 && overview.active.len() == 8
    });
    // The heading over those that run comes to be at the lower edge, and over it.
    for height in (520..580).step_by(12) {
        cx.simulate_resize(size(px(1200.), px(height as f32)));
        cx.update(|window, cx| window.blur(cx));
        // Down over both sections, and from the last one up again.
        for key in ["tab", "shift-tab"] {
            let mut reached: HashSet<String> = focused(cx).into_iter().map(|(label, _)| label).collect();
            let is_left = |reached: &HashSet<String>, ix| {
                let title = format!("Question {ix}, ");
                !reached.iter().any(|label| label.starts_with(&title))
            };
            for _ in 0..50 {
                if (1..=16).any(|ix| is_left(&reached, ix)) {
                    press(cx, key);
                    reached.extend(focused(cx).map(|(label, _)| label));
                }
            }
            let left: Vec<_> = (1..=16).filter(|ix| is_left(&reached, *ix)).collect();
            assert!(left.is_empty(), "{key} in {height} px: {left:?}");
        }
    }
}

#[gpui::test]
fn the_focus_stays_on_its_conversation(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:3"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    wait(cx, |cx| rows(cx).len() == 6);
    let is_on_second =
        |cx: &mut VisualTestContext| focused(cx).is_some_and(|(label, _)| label == "Question 2, main, Idle");
    while !is_on_second(cx) {
        press(cx, "tab");
    }
    // One comes above it, and one goes.
    prompt(&store, cx, harness.conversations[2].id());
    assert!(is_on_second(cx));
    block_on(harness.api.delete_session(&harness.conversations[0].session_file)).unwrap();
    run_until(&store, cx, |store| store.agents.len() == 2);
    assert!(is_on_second(cx));
    press(cx, "enter");
    assert!(store.read_with(cx, |store, _| store.is_open(harness.conversations[1].id())));
}

#[gpui::test]
fn the_focus_stays_out_of_sight_while_the_list_changes(cx: &mut TestAppContext) {
    let harness = Harness::start(&["past-session:60"]);
    let (store, cx) = open_small(&harness, cx);
    wait(cx, |cx| rows(cx).len() > 5);
    while focused(cx).is_none_or(|(label, _)| label != "Question 2, Closed") {
        press(cx, "tab");
    }
    scroll(cx, -2000.);
    let there = first_in_sight(cx);
    for ix in [0, 2] {
        block_on(harness.api.delete_session(&harness.conversations[ix].session_file)).unwrap();
        run_until(&store, cx, |store| !store.sessions.contains_key(&harness.conversations[ix].session_file));
        assert_eq!(first_in_sight(cx), there);
    }
    press(cx, "enter");
    let file = &harness.conversations[1].session_file;
    run_until(&store, cx, |store| {
        store.session().is_some_and(|s| s.agent.session_file.as_ref() == Some(file))
    });
}

#[gpui::test]
fn there_is_a_word_for_an_empty_list(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let proxy = Proxy::new(&harness);
    let has_text = |cx: &mut VisualTestContext, text: &str| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.find("sidebar-state").label() == Some(text)
        })
    };
    proxy.hold_streams(true);
    let (_, cx) = open_window_on(proxy.api.clone(), cx);
    assert!(has_text(cx, "Loading…"));
    proxy.hold_streams(false);
    wait(cx, |cx| rows(cx).len() == 2);
    block_on(harness.api.delete_session(&harness.conversations[0].session_file)).unwrap();
    wait(cx, |cx| rows(cx).is_empty());
    assert!(has_text(cx, "No conversations yet."));
}
