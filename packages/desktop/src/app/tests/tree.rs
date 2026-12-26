//! The session's tree in the review pane. `dev/session-files.ts` draws the one of the `tree` fixture.

use futures_lite::future::block_on;
use gpui_kit::test::{ElementSnapshot, TestEventExt as _};
use gpui_kit::{MouseButton, Role, point, px, size};
use serde_json::{Value, json};

use super::recording::Recording;
use super::review::{open_pane, place_of, scroll_pane, settle};
use super::session::{choose_in_menu, record_notifications, was_notified};
use super::sessions::{click, click_in_dialog};
use super::transcript::draw;
use super::*;
use crate::review::Tab;
use crate::store::TranscriptChanged;
use crate::views::clock::AHEAD;
use crate::views::renders::{REVIEW, TREE, TREE_ROWS, TREES};

const RUNNING: &str = "A run is in progress — tree actions are disabled until it finishes.";
const SUMMARIZE: &str = "Summarize the branch you're leaving";

/// The rows of the fixture.
const ROWS: [&str; 16] = [
    "Plan the cache",
    "A map from paths to parsed files.",
    "Make it a file",
    "A file per project, read at the start.",
    "Test it",
    "Tested.",
    "A file per project was tried and tested.",
    "Keep it in memory",
    "In memory, without a file.",
    "Bound its size",
    "Bounded.",
    "Share it",
    "Shared.",
    "Context compacted (48k tokens)",
    "Measure it first",
    "Measured: parsing takes 40 ms., current",
];

fn shown_tab(store: &Entity<Store>, cx: &mut VisualTestContext) -> Option<Tab> {
    store.read_with(cx, |store, cx| {
        let review = store.review.read(cx).of(open_id(store)?);
        review.pane_open.then_some(review.tab)
    })
}

/// Opens the conversation at `ix` with its pane on the tree.
fn open_tree<'a>(
    harness: &Harness,
    api: &Api,
    ix: usize,
    cx: &'a mut TestAppContext,
) -> (Entity<Store>, &'a mut VisualTestContext) {
    let id = harness.conversations[ix].id();
    harness.wait_for(id, |s| s.git_status.status().is_some());
    let (store, cx) = open_listed(api.clone(), cx);
    record_notifications(cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    select(&store, cx, id);
    open_pane(&store, cx, Tab::Tree);
    (store, cx)
}

/// The names of the rows in sight, with whether each is selected.
fn rows_in_sight(cx: &mut VisualTestContext) -> Vec<(String, bool)> {
    draw(cx);
    let rows = cx.update(|window, _| window.find_all_by_role(Role::TreeItem));
    let name = |row: &ElementSnapshot| row.label().unwrap_or_default().to_string();
    rows.iter().filter(|row| row.visible()).map(|row| (name(row), row.selected() == Some(true))).collect()
}

fn names(cx: &mut VisualTestContext) -> Vec<String> {
    rows_in_sight(cx).into_iter().map(|(name, _)| name).collect()
}

fn selected(cx: &mut VisualTestContext) -> String {
    let mut selected: Vec<_> =
        rows_in_sight(cx).into_iter().filter(|(_, is_selected)| *is_selected).collect();
    assert_eq!(selected.len(), 1);
    selected.remove(0).0
}

fn is_off(cx: &mut VisualTestContext, label: &str) -> bool {
    cx.update(|window, cx| {
        window.render_frame(cx);
        let found = window.find_all_by_label(label);
        found.iter().rfind(|element| element.visible()).expect("it is on screen").disabled() == Some(true)
    })
}

/// Clicks with the pointer over the place, as the row under it shows what can be done with it too.
fn click_at(cx: &mut VisualTestContext, place: Point<Pixels>) {
    cx.update(|window, cx| {
        window.pointer_move(place, None, cx);
        window.render_frame(cx);
        window.pointer_down(place, MouseButton::Left, cx);
        window.pointer_up(place, MouseButton::Left, cx);
    });
    cx.run_until_parked();
}

fn click_label(cx: &mut VisualTestContext, label: &str) {
    let place = place_of(cx, label).center();
    click_at(cx, place);
}

/// Whether a dialog is on screen, also while it goes.
fn has_dialog(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, _| !window.find_all("surface").is_empty())
}

/// Whether the dialog's button that does it is off, and what it says.
fn confirmation(cx: &mut VisualTestContext) -> (String, bool) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        let button = window.find("confirm");
        (button.label().unwrap_or_default().to_owned(), button.disabled() == Some(true))
    })
}

fn confirm(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.click("confirm", cx));
    cx.run_until_parked();
}

/// Opens the dialog that goes to the row.
fn ask(cx: &mut VisualTestContext, row: &str) {
    click_label(cx, row);
    assert_eq!(selected(cx), row);
    // It is off until a conversation that was left has caught up.
    wait(cx, |cx| !is_off(cx, "Go here"));
    click_label(cx, "Go here");
    wait(cx, has_dialog);
    wait(cx, |cx| shows(cx, SUMMARIZE));
}

fn leaf(store: &Store) -> Option<&str> {
    store.session()?.transcript.leaf_id.as_deref()
}

fn moves(proxy: &Proxy) -> Vec<String> {
    proxy.requests("/tree/navigate")
}

fn moved(harness: &Harness, ix: usize, entry: &str, summarize: bool) -> String {
    let body = json!({ "entryId": entry, "summarize": summarize });
    format!("POST /api/agents/{}/tree/navigate {body}", harness.conversations[ix].id())
}

#[gpui::test]
fn the_command_toggles_the_tab_and_the_menu_opens_it(cx: &mut TestAppContext) {
    let harness = Harness::start(&["tree"]);
    let (store, cx) = open_listed(harness.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    select(&store, cx, harness.conversations[0].id());
    let command = |cx: &mut VisualTestContext| {
        type_text(cx, "/tree");
        wait(cx, |cx| shows(cx, "/tree"));
        press(cx, "enter");
    };
    command(cx);
    settle(cx);
    assert_eq!(shown_tab(&store, cx), Some(Tab::Tree));
    command(cx);
    assert_eq!(shown_tab(&store, cx), None);
    cx.update(|window, cx| window.click("session-menu", cx));
    click(cx, "Session tree");
    settle(cx);
    assert_eq!(shown_tab(&store, cx), Some(Tab::Tree));

    // It follows the session on its own, and has no diffs.
    let has = |cx: &mut VisualTestContext, id: &'static str| {
        draw(cx);
        cx.update(|window, _| window.try_find(id).is_some())
    };
    assert!(!has(cx, "refresh-review") && !has(cx, "larger-diff-text"));
    click_label(cx, "Files");
    settle(cx);
    assert!(has(cx, "refresh-review") && has(cx, "larger-diff-text"));
}

#[gpui::test]
fn going_to_another_entry_is_told(cx: &mut TestAppContext) {
    let harness = Harness::start(&["tree"]);
    let id = harness.conversations[0].id();
    let (store, cx) = open_listed(harness.api.clone(), cx);
    select(&store, cx, id);
    let changes = count_events::<TranscriptChanged>(&store, cx);
    let gone = block_on(harness.api.navigate_tree(id, "t0000008", false)).unwrap();
    run_until(&store, cx, |store| store.session().is_some_and(|s| s.seq >= gone.seq.unwrap()));
    let leaf = store.read_with(cx, |store, _| store.session().unwrap().transcript.leaf_id.clone());
    assert_eq!((leaf, changes.get() > 0), (gone.leaf_id, true));
}

#[gpui::test]
fn the_keyboard_goes_through_the_rows(cx: &mut TestAppContext) {
    let harness = Harness::start(&["tree"]);
    let (_, cx) = open_tree(&harness, &harness.api, 0, cx);
    assert_eq!(names(cx), ROWS);
    assert_eq!(selected(cx), ROWS[15]);

    // The tab gives it the focus.
    click_label(cx, "Tree");
    let mut go = |keys: &str, expected: usize| {
        press(cx, keys);
        assert_eq!(selected(cx), ROWS[expected], "{keys}");
    };
    go("up", 14);
    go("down down", 15);
    go("home up", 0);
    go("end", 15);
    go("left", 1);
    // Collapses its branches, then there is no branch point above.
    press(cx, "left left");
    assert_eq!(
        names(cx),
        [ROWS[0], "A map from paths to parsed files., 3 branches hidden"].map(String::from)
    );
}

#[gpui::test]
fn collapsed_branches_stay_so_in_their_conversation(cx: &mut TestAppContext) {
    let harness = Harness::start(&["tree", "tree"]);
    let [first, second] = [0, 1].map(|ix| harness.conversations[ix].id());
    let (store, cx) = open_tree(&harness, &harness.api, 0, cx);
    // From the last branch to the branch point in the second one.
    click_label(cx, ROWS[12]);
    press(cx, "left left");
    let collapsed = "In memory, without a file., 2 branches hidden";
    let mut expected: Vec<&str> = ROWS.to_vec();
    expected.splice(8..13, [collapsed]);
    assert_eq!(names(cx), expected);
    assert_eq!(selected(cx), collapsed);

    select(&store, cx, second);
    open_pane(&store, cx, Tab::Tree);
    assert_eq!(names(cx), ROWS);
    select(&store, cx, first);
    settle(cx);
    assert_eq!(names(cx), expected);
    // The current row is selected when the tab is shown anew.
    assert_eq!(selected(cx), ROWS[15]);

    // Right shows them again, and then goes on.
    click_label(cx, collapsed);
    press(cx, "right");
    assert_eq!((names(cx), selected(cx)), (ROWS.map(String::from).into(), ROWS[8].into()));
    press(cx, "right");
    assert_eq!(selected(cx), ROWS[9]);
    // With the pointer. What is hidden can't stay selected.
    let chevron = place_of(cx, ROWS[1]).left() + px(26.);
    click_label(cx, ROWS[12]);
    let row = place_of(cx, ROWS[1]).center();
    click_at(cx, point(chevron, row.y));
    assert_eq!(
        names(cx),
        [ROWS[0], "A map from paths to parsed files., 3 branches hidden"].map(String::from)
    );
    assert_eq!(selected(cx), "A map from paths to parsed files., 3 branches hidden");
}

#[gpui::test]
fn going_to_a_message_puts_it_in_the_composer(cx: &mut TestAppContext) {
    let harness = Harness::start(&["tree"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_tree(&harness, &proxy.api, 0, cx);
    // Enter does nothing on the current row.
    click_label(cx, ROWS[15]);
    press(cx, "enter");
    assert!(!has_dialog(cx) && is_off(cx, "Go here"));

    click_label(cx, ROWS[4]);
    press(cx, "enter");
    wait(cx, |cx| shows(cx, SUMMARIZE));
    click_label(cx, "Cancel");
    wait(cx, |cx| !has_dialog(cx));
    assert!(moves(&proxy).is_empty());

    ask(cx, ROWS[4]);
    proxy.hold_answers(Some("/tree/navigate"));
    confirm(cx);
    wait(cx, |cx| confirmation(cx) == ("Moving…".into(), true));
    assert!(is_off(cx, "Cancel"));
    proxy.hold_answers(None);
    wait(cx, |cx| !has_dialog(cx));
    assert_eq!(moves(&proxy), [moved(&harness, 0, "t0000007", false)]);
    store.read_with(cx, |store, _| assert_eq!(leaf(store), Some("t0000006")));
    // The pane stays, with the row picked, and the message goes on from there.
    assert_eq!(selected(cx), ROWS[4]);
    assert!(names(cx).contains(&format!("{}, current", ROWS[3])));
    wait(cx, |cx| draft_text(&store, cx) == "Test it");
    type_text(cx, " twice");
    assert_eq!(draft_text(&store, cx), "Test it twice");

    // The leaf is there already.
    record_notifications(cx);
    ask(cx, ROWS[4]);
    confirm(cx);
    wait(cx, |cx| was_notified(cx, "Navigation cancelled"));
    assert_eq!((has_dialog(cx), confirmation(cx)), (true, ("Go here".into(), false)));
}

#[gpui::test]
fn the_branch_that_is_left_can_be_summarized(cx: &mut TestAppContext) {
    let harness = Harness::start(&["tree"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_tree(&harness, &proxy.api, 0, cx);
    ask(cx, ROWS[12]);
    click_label(cx, SUMMARIZE);
    proxy.hold(Some("/tree/navigate"));
    confirm(cx);
    wait(cx, |cx| confirmation(cx) == ("Summarizing…".into(), true));
    assert!(shows(cx, "Summarizing the branch you're leaving — this can take a while."));

    // It can't be dismissed meanwhile, nor asked for twice.
    press(cx, "escape enter");
    click_at(cx, point(px(20.), px(780.)));
    assert!(has_dialog(cx) && confirmation(cx).1 && !shows(cx, "Close"));

    // The dialog waits for the stream.
    proxy.stall_after(Some("\"branch_summary\""));
    proxy.hold(None);
    wait(cx, |cx| !has_dialog(cx));
    assert_eq!(moves(&proxy), [moved(&harness, 0, "t0000015", true)]);
    store.read_with(cx, |store, _| {
        let entries = &store.session().unwrap().transcript.entries;
        let summary = entries.last().unwrap();
        assert_eq!((leaf(store), summary.parent_id.as_deref()), (Some(&*summary.id), Some("t0000015")));
    });
    proxy.stall_after(None);
    assert!(names(cx).contains(&"mini summary, current".into()));
    assert_eq!(draft_text(&store, cx), "");
}

#[gpui::test]
fn in_a_narrow_window_the_conversation_comes_back(cx: &mut TestAppContext) {
    let harness = Harness::start(&["tree"]);
    let (store, cx) = open_tree(&harness, &harness.api, 0, cx);
    cx.simulate_resize(size(px(800.), px(600.)));
    assert!(!shows(cx, "Message"));
    ask(cx, ROWS[9]);
    confirm(cx);
    wait(cx, |cx| !has_dialog(cx) && shows(cx, "Message"));
    assert_eq!(shown_tab(&store, cx), None);
    wait(cx, |cx| draft_text(&store, cx) == "Bound its size");
    type_text(cx, "?");
    assert_eq!(draft_text(&store, cx), "Bound its size?");

    open_pane(&store, cx, Tab::Tree);
    click_label(cx, ROWS[2]);
    click_label(cx, "Fork from here");
    wait(cx, |cx| was_notified(cx, "Forked into a new session") && shows(cx, "Message"));
    assert_eq!((shown_tab(&store, cx), draft_text(&store, cx)), (None, "Make it a file".into()));
}

#[gpui::test]
fn a_refused_move_changes_nothing(cx: &mut TestAppContext) {
    let harness = Harness::start(&["tree"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_tree(&harness, &proxy.api, 0, cx);
    proxy.fail(Some("/tree/navigate"));
    ask(cx, ROWS[5]);
    confirm(cx);
    wait(cx, |cx| was_notified(cx, "git failed:\nno luck"));
    assert!(has_dialog(cx) && !confirmation(cx).1 && !is_off(cx, "Cancel"));
    store.read_with(cx, |store, _| assert_eq!(leaf(store), Some("t0000018")));
    // It can be tried again.
    proxy.fail(None);
    confirm(cx);
    wait(cx, |cx| !has_dialog(cx));
    assert_eq!(moves(&proxy), [(); 2].map(|()| moved(&harness, 0, "t0000008", false)));
    run_until(&store, cx, |store| leaf(store) == Some("t0000008"));
}

#[gpui::test]
fn the_entry_that_was_asked_about_is_the_one_gone_to(cx: &mut TestAppContext) {
    let harness = Harness::start(&["tree"]);
    let proxy = Proxy::new(&harness);
    let id = harness.conversations[0].id();
    let (store, cx) = open_tree(&harness, &proxy.api, 0, cx);
    ask(cx, ROWS[8]);
    // Two rows come above it, in the first branch, and the leaf goes there.
    block_on(harness.api.navigate_tree(id, "t0000008", false)).unwrap();
    drop(block_on(harness.api.prompt(id, "Go on", &[], None)));
    run_until(&store, cx, |store| store.session().unwrap().transcript.entries.len() == 20);
    let expected = [&ROWS[..6], &["Go on", "echo: Go on, current"], &ROWS[6..15]].concat();
    let shown = names(cx);
    assert_eq!(shown[..expected.len()], expected);
    assert_eq!(selected(cx), ROWS[8]);
    // The run ends after its last entry.
    wait(cx, |cx| !confirmation(cx).1);
    confirm(cx);
    wait(cx, |cx| !has_dialog(cx));
    assert_eq!(moves(&proxy), [moved(&harness, 0, "t0000011", false)]);
    run_until(&store, cx, |store| leaf(store) == Some("t0000011"));
}

#[gpui::test]
fn the_dialog_goes_with_its_conversation(cx: &mut TestAppContext) {
    let harness = Harness::start(&["tree", "tree"]);
    let proxy = Proxy::new(&harness);
    let [first, second] = [0, 1].map(|ix| harness.conversations[ix].id());
    let (store, cx) = open_tree(&harness, &proxy.api, 0, cx);
    ask(cx, ROWS[5]);
    select(&store, cx, second);
    wait(cx, |cx| !has_dialog(cx));
    press(cx, "enter");
    assert!(moves(&proxy).is_empty());

    // The same agent, with another session in which the entry is too.
    select(&store, cx, first);
    settle(cx);
    ask(cx, ROWS[5]);
    block_on(harness.api.fork(first, "t0000017")).unwrap();
    wait(cx, |cx| !has_dialog(cx));
    assert!(moves(&proxy).is_empty());

    // Once it was confirmed it is done, and what is on screen by then stays as it is.
    select(&store, cx, second);
    open_pane(&store, cx, Tab::Tree);
    ask(cx, ROWS[4]);
    proxy.hold(Some("/tree/navigate"));
    confirm(cx);
    wait(cx, |cx| confirmation(cx) == ("Moving…".into(), true));
    select(&store, cx, first);
    wait(cx, |cx| !has_dialog(cx));
    cx.simulate_resize(size(px(800.), px(600.)));
    let before = store.read_with(cx, |store, _| leaf(store).map(str::to_owned));
    proxy.hold(None);
    harness.wait_for(second, |s| s.transcript.leaf_id.as_deref() == Some("t0000006"));
    wait(cx, |_| !moves(&proxy).is_empty());
    cx.run_until_parked();
    assert_eq!(store.read_with(cx, |store, _| leaf(store).map(str::to_owned)), before);
    assert_eq!((shown_tab(&store, cx), draft_text(&store, cx)), (Some(Tab::Tree), String::new()));
    select(&store, cx, second);
    run_until(&store, cx, |store| leaf(store) == Some("t0000006"));
    wait(cx, |cx| draft_text(&store, cx) == "Test it");
}

#[gpui::test]
fn nothing_moves_during_a_run(cx: &mut TestAppContext) {
    let harness = Harness::start(&["tree"]);
    let proxy = Proxy::new(&harness);
    let id = harness.conversations[0].id();
    let (store, cx) = open_tree(&harness, &proxy.api, 0, cx);
    ask(cx, ROWS[4]);
    assert!(!shows(cx, RUNNING));
    // One that starts while the dialog is open.
    proxy.stall_after(Some("\"agent_start\""));
    drop(block_on(harness.api.prompt(id, "Go on", &[], None)));
    wait(cx, |cx| shows(cx, RUNNING));
    assert!(confirmation(cx).1);
    confirm(cx);
    press(cx, "enter");
    assert!(has_dialog(cx) && moves(&proxy).is_empty());
    click_label(cx, "Cancel");
    wait(cx, |cx| !has_dialog(cx));
    click_label(cx, ROWS[2]);
    assert!(is_off(cx, "Go here") && is_off(cx, "Fork from here") && shows(cx, RUNNING));
    press(cx, "enter");
    assert!(!has_dialog(cx));

    proxy.stall_after(None);
    run_until(&store, cx, |store| !is_running(store));
    assert!(!shows(cx, RUNNING));
    assert!(!is_off(cx, "Go here") && !is_off(cx, "Fork from here"));

    // Nor without pi.
    drop(harness.api.prompt(id, "crash", &[], None));
    run_until(&store, cx, |store| store.session().is_some_and(|s| s.agent.status == "exited"));
    assert!(is_off(cx, "Go here") && is_off(cx, "Fork from here"));
}

#[gpui::test]
fn a_message_is_forked_from(cx: &mut TestAppContext) {
    let harness = Harness::start(&["tree"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_tree(&harness, &proxy.api, 0, cx);
    // Only what the user said can be.
    click_label(cx, ROWS[5]);
    assert!(!shows(cx, "Fork from here"));
    click_label(cx, ROWS[11]);
    proxy.hold(Some("\"fork\""));
    click_label(cx, "Fork from here");
    wait(cx, |_| !proxy.requests("\"fork\"").is_empty());
    assert!(is_off(cx, "Fork from here") && is_off(cx, "Go here"));
    proxy.hold(None);
    wait(cx, |cx| was_notified(cx, "Forked into a new session"));
    assert_eq!(proxy.commands(), [json!({ "type": "fork", "entryId": "t0000014" })]);
    let last = format!("{}, current", ROWS[8]);
    wait(cx, |cx| names(cx) == [ROWS[0], ROWS[1], ROWS[6], ROWS[7], &last]);
    assert_eq!(shown_tab(&store, cx), Some(Tab::Tree));
    assert_eq!(draft_text(&store, cx), "Share it");
    type_text(cx, "d");
    assert_eq!(draft_text(&store, cx), "Share itd");
}

#[gpui::test]
fn a_fork_leaves_the_user_where_they_went(cx: &mut TestAppContext) {
    // Fake pi has the messages that the menu offers.
    let harness = Harness::start(&["tree", "dev/session.jsonl", "chat"]);
    let proxy = Proxy::new(&harness);
    let [tree, recorded, chat] = [0, 1, 2].map(|ix| harness.conversations[ix].id());
    let (store, cx) = open_tree(&harness, &proxy.api, 0, cx);
    let draft_of = |cx: &mut VisualTestContext, id: &str| {
        store.read_with(cx, |store, cx| store.drafts.read(cx).get(id).map(|draft| draft.text.clone()))
    };
    let reviewed = "Fix it, and have a reviewer look at the change.";
    for (ix, (id, message)) in [(tree, ROWS[11]), (recorded, reviewed)].into_iter().enumerate() {
        select(&store, cx, id);
        proxy.hold_answers(Some("\"fork\""));
        if id == tree {
            click_label(cx, message);
            click_label(cx, "Fork from here");
        } else {
            choose_in_menu(cx, "Fork");
            click_in_dialog(cx, message);
        }
        wait(cx, |_| proxy.requests("\"fork\"").len() == ix + 1);
        select(&store, cx, chat);
        type_text(cx, "mine");
        proxy.hold_answers(None);
        wait(cx, |cx| draft_of(cx, id).as_deref() == Some(message));
        assert!(store.read_with(cx, |store, _| store.is_open(chat)));
        assert_eq!(draft_text(&store, cx), "mine".repeat(ix + 1));
        wait(cx, |cx| !has_dialog(cx));
    }
    // It is there when they come back.
    select(&store, cx, tree);
    assert_eq!(draft_text(&store, cx), ROWS[11]);
}

#[gpui::test]
fn a_streamed_word_does_not_render_the_tree(cx: &mut TestAppContext) {
    let harness = Harness::start(&["long-stream@20"]);
    let proxy = Proxy::new(&harness);
    let id = harness.conversations[0].id();
    let (store, cx) = open_tree(&harness, &proxy.api, 0, cx);
    assert!(shows(cx, "No messages yet"));
    proxy.stall_after(Some("\"text_delta\""));
    send_prompt(&store, cx, id);
    run_until(&store, cx, |store| store.session().unwrap().live.streaming.is_some());
    wait(cx, |cx| shows(cx, RUNNING));
    let seq = |store: &Store| store.session().unwrap().seq;
    let next_word = |cx: &mut VisualTestContext| {
        let shown = store.read_with(cx, |store, _| seq(store));
        proxy.let_through();
        run_until(&store, cx, |store| seq(store) > shown);
    };
    // The first one can draw the whole window once, for the kit to know the order of the texts.
    next_word(cx);
    let counts = || (TREE.get(), TREES.get(), REVIEW.get());
    let before = counts();
    for _ in 0..20 {
        next_word(cx);
    }
    assert_eq!(counts(), before);

    // What is committed is in it.
    let made = TREES.get();
    proxy.stall_after(None);
    run_until(&store, cx, |store| !is_running(store));
    assert!(TREES.get() > made && selected(cx).ends_with(", current"));
    // Once git was read after the run, nothing draws it, however long it is there.
    wait(cx, |cx| {
        let before = counts();
        cx.executor().advance_clock(Duration::from_secs(600));
        cx.run_until_parked();
        counts() == before
    });
}

#[gpui::test]
fn the_times_are_drawn_when_one_in_sight_is_another(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let id = harness.conversations[0].id();
    let (store, cx) = open_tree(&harness, &harness.api, 0, cx);
    send_prompt(&store, cx, id);
    run_until(&store, cx, |store| {
        store.session().unwrap().transcript.entries.len() == 4 && !is_running(store)
    });
    settle(cx);
    let after = |cx: &mut VisualTestContext, minutes: f64| {
        let before = TREE.get();
        AHEAD.set(AHEAD.get() + minutes * 60_000.);
        cx.executor().advance_clock(Duration::from_secs(60));
        cx.run_until_parked();
        TREE.get() - before
    };
    assert_eq!([after(cx, 1.), after(cx, 1.), after(cx, 0.)], [1, 1, 0]);
}

fn message(role: &str, text: &str) -> Value {
    json!({ "role": role, "content": [{ "type": "text", "text": text }], "stopReason": "stop" })
}

#[gpui::test]
fn of_a_long_session_only_the_rows_in_sight_are_drawn(cx: &mut TestAppContext) {
    let messages = (0..20_000).map(|ix| match ix % 2 {
        0 => message("user", &format!("Question {ix}")),
        _ => message("assistant", &format!("Answer {ix}")),
    });
    let recording = Recording::messages(&messages.collect::<Vec<_>>());
    let harness = Harness::start(&[recording.path()]);
    TREE_ROWS.set(0);
    let (_, cx) = open_tree(&harness, &harness.api, 0, cx);
    assert!(rows_in_sight(cx).contains(&("Answer 19999, current".into(), true)));
    click_label(cx, "Tree");
    press(cx, "home");
    assert_eq!(selected(cx), "Question 0");
    scroll_pane(cx, 5000.);
    assert!(!names(cx).contains(&"Question 0".into()));
    // The selected row comes back into sight.
    press(cx, "down");
    assert_eq!(selected(cx), "Answer 1");
    assert!((10..2000).contains(&TREE_ROWS.get()), "{}", TREE_ROWS.get());
    assert_eq!(TREES.get(), 1);
}

#[gpui::test]
fn what_is_in_sight_stays_in_place_when_the_tree_changes(cx: &mut TestAppContext) {
    let harness = Harness::start(&["tree"]);
    let id = harness.conversations[0].id();
    let (store, cx) = open_listed(harness.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(300.)));
    select(&store, cx, id);
    open_pane(&store, cx, Tab::Tree);
    click_label(cx, ROWS[15]);
    let place = |cx: &mut VisualTestContext| place_of(cx, ROWS[13]).top();
    let before = place(cx);
    assert!(!names(cx).contains(&ROWS[0].into()));
    // Two rows come above those in sight.
    block_on(harness.api.navigate_tree(id, "t0000008", false)).unwrap();
    drop(block_on(harness.api.prompt(id, "Go on", &[], None)));
    // While it runs, a line above the rows says so.
    let is_done =
        |store: &Store| store.session().unwrap().transcript.entries.len() == 20 && !is_running(store);
    run_until(&store, cx, is_done);
    assert_eq!(place(cx), before);
    assert_eq!(selected(cx), "Measured: parsing takes 40 ms.");
}

#[gpui::test]
fn the_text_of_a_row_is_one_visible_line(cx: &mut TestAppContext) {
    let messages = [
        message("user", "Open\n\nit\u{202e}txt.exe"),
        message("assistant", &"long ".repeat(1000)),
        json!({ "role": "assistant", "content": [], "stopReason": "error", "errorMessage": "Over\u{200b}loaded" }),
    ];
    let recording = Recording::messages(&messages);
    let harness = Harness::start(&[recording.path()]);
    let (_, cx) = open_tree(&harness, &harness.api, 0, cx);
    let names = names(cx);
    assert_eq!(names[0], "Open it\\u{202e}txt.exe");
    assert_eq!(names[1].chars().count(), 200);
    assert_eq!(names[2], "Error: Over\\u{200b}loaded, current");
    click_label(cx, &names[0]);
    click_label(cx, "Go here");
    wait(cx, |cx| shows(cx, SUMMARIZE));
    assert_eq!(cx.update(|window, _| window.find_all_by_label(&names[0]).len()), 2);
}
