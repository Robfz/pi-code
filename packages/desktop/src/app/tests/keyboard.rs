//! The commands, whatever runs them.

use futures_lite::future::block_on;

use super::*;
use crate::commands::{self, Command};

fn run(cx: &mut VisualTestContext, command: Command) {
    cx.update(|window, cx| commands::run(command, window, cx));
    cx.run_until_parked();
}

fn is_available(cx: &mut VisualTestContext, command: Command) -> bool {
    cx.update(|_, cx| commands::is_available(command, cx))
}

#[gpui::test]
fn stepping_goes_around_the_running_conversations_of_the_folder(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:4", "chat"]);
    let ids: Vec<&str> = harness.conversations.iter().map(|c| c.id()).collect();
    // One in the middle doesn't run.
    block_on(harness.api.close_agent(ids[1])).unwrap();
    let (store, cx) = open_listed(harness.api.clone(), cx);
    // Without a conversation there is no folder to step in.
    run(cx, Command::NextConversation);
    assert!(store.read_with(cx, |store, _| store.conversation.is_none()));
    assert!(!is_available(cx, Command::NextConversation));

    select(&store, cx, ids[0]);
    assert!(is_available(cx, Command::NextConversation));
    let mut step = |command, expected| {
        run(cx, command);
        assert_eq!(
            store.read_with(cx, |store, _| open_id(store).map(str::to_owned)).as_deref(),
            Some(expected)
        );
    };
    step(Command::NextConversation, ids[2]);
    step(Command::NextConversation, ids[3]);
    step(Command::NextConversation, ids[0]);
    step(Command::PreviousConversation, ids[3]);
    step(Command::PreviousConversation, ids[2]);
    // Alone in its folder, it stays.
    select(&store, cx, ids[4]);
    run(cx, Command::NextConversation);
    assert!(store.read_with(cx, |store, _| store.is_open(ids[4]) && store.opening().is_none()));
    assert!(!is_available(cx, Command::PreviousConversation));
}

#[gpui::test]
fn stepping_from_one_that_exited_goes_to_an_end(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat:3"]);
    let ids = [0, 1, 2].map(|ix| harness.conversations[ix].id());
    drop(harness.api.prompt(ids[1], "crash", &[], None));
    harness.wait_for(ids[1], |s| s.agent.status == "exited");
    let (store, cx) = open_listed(harness.api.clone(), cx);
    for (command, expected) in [(Command::NextConversation, 0), (Command::PreviousConversation, 2)] {
        select(&store, cx, ids[1]);
        run(cx, command);
        assert!(store.read_with(cx, |store, _| store.is_open(ids[expected])));
    }
    // Nothing was started.
    assert_eq!(harness.snapshot(ids[1]).agent.status, "exited");
}

#[gpui::test]
fn a_position_is_that_of_a_running_conversation(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout", "chat:2"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    // Whatever their folder, the one prompted last first.
    let running = store.read_with(cx, |store, _| {
        let overview = store.overview();
        overview.running.iter().map(|listed| listed.row.key.to_string()).collect::<Vec<_>>()
    });
    assert_eq!(running.len(), 4);
    for (ix, id) in running.iter().enumerate() {
        run(cx, Command::GoToConversation(ix as u8 + 1));
        assert!(store.read_with(cx, |store, _| store.is_open(id)));
    }
    for position in [0, 5, 9] {
        assert!(!is_available(cx, Command::GoToConversation(position)));
        run(cx, Command::GoToConversation(position));
        assert!(store.read_with(cx, |store, _| store.is_open(&running[3])));
    }
}

#[gpui::test]
fn the_sidebar_gives_its_room_to_the_conversation(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, harness.conversations[0].id());
    assert!(shows(cx, "Conversations"));
    let left = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.find_by_label("Message").bounds().left()
        })
    };
    let before = left(cx);
    run(cx, Command::ToggleSidebar);
    assert!(!shows(cx, "Conversations"));
    assert!(left(cx) < before);
    cx.update(|window, cx| window.click("open-sidebar", cx));
    assert!(shows(cx, "Conversations"));
    assert_eq!(left(cx), before);
}

#[gpui::test]
fn a_new_conversation_is_asked_for_where_the_user_is(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, harness.conversations[0].id());
    run(cx, Command::NewConversation);
    wait(cx, super::sessions::has_dialog);
    press(cx, "escape");
    wait(cx, |cx| !super::sessions::has_dialog(cx));
    assert!(store.read_with(cx, |store, _| store.is_open(harness.conversations[0].id())));
}
