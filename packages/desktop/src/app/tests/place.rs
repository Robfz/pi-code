//! Launching again: the window is where it was, on the conversation that was open.

use std::fs;

use futures_lite::future::block_on;
use gpui_kit::{AnyWindowHandle, Bounds, Pixels, WindowBounds, px, size};

use super::proxy::Proxy;
use super::*;
use crate::data_dir::{self, TestDir};

fn has_open(id: &str) -> impl Fn(&Store) -> bool {
    move |store| store.is_open(id) && store.session().is_some()
}

#[gpui::test]
fn the_conversation_last_open_is_opened_and_seen_once_the_window_is_active(cx: &mut TestAppContext) {
    let _folder = TestDir::new("place-conversation", cx);
    let harness = Harness::start(&["short-answer", "short-answer"]);
    let id = harness.conversations[1].id();
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, id);
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    drop(block_on(harness.api.prompt(id, "Go", &[], None)));
    harness.wait_for(id, |s| s.agent.attention == "finished");

    let (store, cx) = open_window(&harness, cx);
    cx.deactivate_window();
    run_until(&store, cx, has_open(id));
    thread::sleep(Duration::from_millis(200));
    assert_eq!(harness.snapshot(id).agent.attention, "finished");
    cx.update(|window, _| window.activate_window());
    run_until(&store, cx, |store| attention(store, id) == "none");
}

#[gpui::test]
fn a_conversation_that_is_gone_is_not_opened(cx: &mut TestAppContext) {
    let _folder = TestDir::new("place-gone", cx);
    let mut harness = Harness::start(&["history", "history"]);
    let [first, second] = [0, 1].map(|ix| harness.conversations[ix].id().to_owned());
    let proxy = Proxy::new(&harness);
    let file = cx.update(|cx| data_dir::file("places", proxy.api.base(), cx)).unwrap();
    let stored = || fs::read_to_string(&file).unwrap();
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    select(&store, cx, &first);
    select(&store, cx, &second);
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();

    block_on(harness.api.close_agent(&second)).unwrap();
    let listed = |store: &Store| store.agents.contains_key(&first);
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    run_until(&store, cx, |store| listed(store) && store.conversation.is_none());
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert_eq!(proxy.snapshots(), 2, "of the first launch");
    assert!(!stored().contains(&second), "forgotten");

    // One that wasn't looked for yet is kept.
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    select(&store, cx, &first);
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    harness.stop();
    let (_, cx) = open_window_on(proxy.api.clone(), cx);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    cx.deactivate_window();
    cx.update(|window, _| window.remove_window());
    assert!(stored().contains(&first));
}

#[gpui::test]
fn a_conversation_that_ended_the_app_is_not_opened_at_launch(cx: &mut TestAppContext) {
    let _folder = TestDir::new("place-ended", cx);
    let harness = Harness::start(&["history"]);
    let id = harness.conversations[0].id();
    let file = cx.update(|cx| data_dir::file("places", harness.api.base(), cx)).unwrap();
    let stored = || fs::read_to_string(&file).unwrap();
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, id);
    let ended = stored();
    assert!(ended.contains(id) && ended.contains("\"opening\":true"), "{ended}");
    cx.executor().advance_clock(Duration::from_secs(5));
    cx.run_until_parked();
    assert!(stored().contains("\"opening\":false"), "it was opened");
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();

    // As the app leaves it when it ends at once, first while it restores what was open.
    let (store, cx) = open_window(&harness, cx);
    run_until(&store, cx, has_open(id));
    assert!(stored().contains("\"opening\":true"));
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert!(stored().contains("\"opening\":false"), "closed by the user");
    fs::write(&file, ended).unwrap();
    let (store, cx) = open_window(&harness, cx);
    run_until(&store, cx, |store| store.agents.contains_key(id));
    assert!(store.read_with(cx, |store, _| store.conversation.is_none() && !store.is_restoring()));
    select(&store, cx, id);
}

/// Launches the app as `main` does.
fn launch_app(api: &Api, agent: Option<&str>, cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Store>) {
    let opening = cx.update(|cx| super::super::open(api.clone(), agent.map(str::to_owned), cx));
    let (window, app) = cx.foreground_executor().block_test(opening).expect("the window opens");
    (window, app.read_with(cx, |app, _| app.store.clone()))
}

#[gpui::test]
fn an_agent_asked_for_wins_and_the_window_is_where_it_was(cx: &mut TestAppContext) {
    let _folder = TestDir::new("place-window", cx);
    cx.executor().allow_parking();
    cx.update(super::super::init);
    let harness = Harness::start(&["history", "history"]);
    let [first, second] = [0, 1].map(|ix| harness.conversations[ix].id());
    let bounds = |window: AnyWindowHandle, cx: &mut TestAppContext| -> Bounds<Pixels> {
        window.update(cx, |_, window, _| window.bounds()).unwrap()
    };

    let (window, store) = launch_app(&harness.api, Some(first), cx);
    run_until(&store, &mut VisualTestContext::from_window(window, cx), has_open(first));
    assert_eq!(bounds(window, cx).size, size(px(1200.), px(900.)));
    cx.simulate_window_resize(window, size(px(1300.), px(1000.)));
    cx.simulate_window_resize(window, size(px(900.), px(700.)));
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    let left = bounds(window, cx);
    window.update(cx, |_, window, _| window.remove_window()).unwrap();

    let (window, store) = launch_app(&harness.api, Some(second), cx);
    assert_eq!(bounds(window, cx), left);
    let cx = &mut VisualTestContext::from_window(window, cx);
    run_until(&store, cx, has_open(second));
    run_until(&store, cx, |store| store.agents.len() == 2);
    assert!(store.read_with(cx, |store, _| store.is_open(second)));
}

#[gpui::test]
fn a_window_in_fullscreen_keeps_the_bounds_it_goes_back_to(cx: &mut TestAppContext) {
    let _folder = TestDir::new("place-fullscreen", cx);
    cx.executor().allow_parking();
    cx.update(super::super::init);
    let harness = Harness::start(&[]);
    let settle = |cx: &mut TestAppContext| {
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
    };
    let (window, _) = launch_app(&harness.api, None, cx);
    cx.simulate_window_resize(window, size(px(900.), px(700.)));
    settle(cx);
    let bounds = window.update(cx, |_, window, _| window.bounds()).unwrap();
    window.update(cx, |_, window, _| window.toggle_fullscreen()).unwrap();
    // On the way.
    cx.simulate_window_resize(window, size(px(1500.), px(1000.)));
    cx.simulate_window_resize(window, size(px(1920.), px(1080.)));
    settle(cx);
    let options = cx.update(|cx| Place::read(harness.api.base(), cx).window_options(cx));
    assert_eq!(options.window_bounds, Some(WindowBounds::Fullscreen(bounds)));
}
