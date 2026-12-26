//! Making and removing worktrees.

use std::path::Path;

use futures_lite::future::{block_on, poll_once};
use gpui_kit::{px, size};
use pi_code_client::protocol::SidebarPatch;

use super::delete::{asks, asks_nothing, can_confirm, click_confirm, confirm};
use super::proxy::Proxy;
use super::session::{record_notifications, was_notified};
use super::sessions::{click, has_dialog};
use super::*;
use crate::views::{TYPING_PAUSE, worktree_dialogs};

#[gpui::test]
fn one_worktree_is_removed_at_a_time(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let proxy = Proxy::new(&harness);
    let [fix, docs] = ["Fix the parser", "Write the docs"].map(|title| harness.titled(title));
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    select(&store, cx, fix.id());

    // Refused, as it has changes: everything is still there.
    let mut refused = store.update(cx, |store, cx| store.remove_worktree(&docs.cwd, false, cx)).unwrap();
    let mut error = None;
    wait(cx, |_| {
        error = block_on(poll_once(&mut refused));
        error.is_some()
    });
    assert_eq!(error.unwrap().unwrap_err().code(), Some("worktree_dirty"));
    assert!(docs.has_file());

    // Its conversation is closed before the folder goes, and its session with it.
    proxy.hold_answers(Some("DELETE"));
    drop(store.update(cx, |store, cx| store.remove_worktree(&fix.cwd, false, cx)).unwrap());
    store.update(cx, |store, cx| {
        assert_eq!(store.removing(), Some(fix.cwd.as_str()));
        assert!(store.remove_worktree(&docs.cwd, true, cx).is_none());
    });
    run_until(&store, cx, |store| store.closed.is_some());
    assert!(!store.read_with(cx, |store, _| store.can_reopen()));
    proxy.hold_answers(None);
    run_until(&store, cx, |store| store.removing().is_none());
    assert!(!fix.has_file() && docs.has_file());
    assert!(!store.read_with(cx, |store, _| store.can_reopen()));
}

// ---------------------------------------------------------------------------
// The dialogs that remove one

fn ask(store: &Entity<Store>, cx: &mut VisualTestContext, path: &str) {
    let label = path.rsplit('/').next().unwrap().to_owned();
    cx.update(|window, cx| {
        worktree_dialogs::confirm_remove(path.to_owned(), label.into(), store, window, cx);
    });
}

fn text_of(path: &str) -> String {
    format!(
        "Deletes {path} and its conversations (moved to the Trash) and stops the live ones; the branch is kept."
    )
}

fn sent(path: &str, force: bool) -> String {
    let force = if force { ",\"force\":true" } else { "" };
    format!("DELETE /api/worktrees {{\"path\":\"{path}\"{force}}}")
}

fn branches(harness: &Harness) -> Vec<String> {
    let main = harness.titled("Plan the release");
    let branches = main.git(&["branch", "--format=%(refname:short)"]);
    branches.lines().map(str::to_owned).collect()
}

fn exists(path: &str) -> bool {
    Path::new(path).exists()
}

#[gpui::test]
fn the_one_asked_about_is_removed_whatever_happens_meanwhile(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let proxy = Proxy::new(&harness);
    let [main, fix, docs, container] =
        ["Plan the release", "Fix the parser", "Write the docs", "Set up the repository"]
            .map(|title| harness.titled(title));
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    record_notifications(cx);

    // Cancelled, nothing is sent.
    ask(&store, cx, &fix.cwd);
    asks(cx, "Remove fix-parser?");
    assert!(shows(cx, &text_of(&fix.cwd)));
    press(cx, "escape");
    asks_nothing(cx);

    // Another worktree comes first in the list, and is on screen.
    ask(&store, cx, &fix.cwd);
    let agent = block_on(harness.api.open_session(&docs.session_file)).unwrap();
    harness.wait_for(&agent.id, |s| s.agent.status == "ready");
    drop(harness.api.prompt(&agent.id, "Go", &[], None));
    run_until(&store, cx, |store| {
        let overview = store.overview();
        overview.running.first().is_some_and(|listed| *listed.row.key == *agent.id)
    });
    select(&store, cx, &agent.id);
    confirm(cx, "Remove fix-parser?");
    wait(cx, |cx| was_notified(cx, "Removed fix-parser"));
    assert_eq!(proxy.requests("DELETE"), [sent(&fix.cwd, false)]);
    assert!(!exists(&fix.cwd) && !fix.has_file());
    assert!([main, docs, container].iter().all(|other| exists(&other.cwd) && other.has_file()));
    assert_eq!(branches(&harness), ["docs", "fix-parser", "gone", "main"]);
    assert!(exists(&format!("{}/draft.md", docs.cwd)));
    assert!(store.read_with(cx, |store, _| store.is_open(&agent.id)));
}

#[gpui::test]
fn changes_are_only_lost_when_asked_again(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let proxy = Proxy::new(&harness);
    let [main, fix, docs] =
        ["Plan the release", "Fix the parser", "Write the docs"].map(|title| harness.titled(title));
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    record_notifications(cx);
    let is_free = |store: &Store| store.removing().is_none();
    let again = "Remove docs anyway?";

    // A double click on the first question doesn't answer the second.
    ask(&store, cx, &docs.cwd);
    confirm(cx, "Remove docs?");
    asks(cx, again);
    assert!(shows(cx, "docs has uncommitted changes or submodules. Changes will be lost."));
    assert!(shows(cx, &docs.cwd));
    // Once it is in its place.
    cx.executor().advance_clock(TYPING_PAUSE / 2);
    click_confirm(cx);
    press(cx, "enter");
    asks(cx, again);
    assert!(store.read_with(cx, |store, _| is_free(store)));
    press(cx, "escape");
    asks_nothing(cx);
    assert_eq!(proxy.requests("DELETE"), [sent(&docs.cwd, false)]);

    // Another one, and then the same, start again without force.
    ask(&store, cx, &fix.cwd);
    confirm(cx, "Remove fix-parser?");
    wait(cx, |cx| was_notified(cx, "Removed fix-parser"));
    ask(&store, cx, &docs.cwd);
    confirm(cx, "Remove docs?");
    asks(cx, again);
    assert!(docs.has_file() && exists(&format!("{}/draft.md", docs.cwd)));
    // It is about the same one, whatever is on screen.
    select(&store, cx, main.id());
    confirm(cx, again);
    wait(cx, |cx| was_notified(cx, "Removed docs"));
    let requests =
        [sent(&docs.cwd, false), sent(&fix.cwd, false), sent(&docs.cwd, false), sent(&docs.cwd, true)];
    assert_eq!(proxy.requests("DELETE"), requests);
    assert!(!exists(&docs.cwd) && !docs.has_file());
    assert!(exists(&main.cwd) && main.has_file());
    assert_eq!(branches(&harness), ["docs", "fix-parser", "gone", "main"]);
    asks_nothing(cx);
}

#[gpui::test]
fn none_is_asked_about_while_one_is_removed(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let proxy = Proxy::new(&harness);
    let [fix, docs, gone] =
        ["Fix the parser", "Write the docs", "Try another cache"].map(|title| harness.titled(title));
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    record_notifications(cx);
    // Two questions at once, of which the one below is confirmed while the other's removal runs.
    proxy.hold(Some("DELETE"));
    ask(&store, cx, &docs.cwd);
    ask(&store, cx, &fix.cwd);
    confirm(cx, "Remove fix-parser?");
    asks(cx, "Remove docs?");
    ask(&store, cx, &gone.cwd);
    confirm(cx, "Remove docs?");
    wait(cx, |cx| was_notified(cx, "Another worktree is being removed"));
    asks_nothing(cx);
    assert!(exists(&fix.cwd) && fix.has_file());
    proxy.hold(None);
    wait(cx, |cx| was_notified(cx, "Removed fix-parser"));
    assert_eq!(proxy.requests("DELETE"), [sent(&fix.cwd, false)]);
    assert!(!exists(&fix.cwd) && exists(&docs.cwd) && docs.has_file() && gone.has_file());

    // One whose folder is gone still has its conversations.
    ask(&store, cx, &gone.cwd);
    confirm(cx, "Remove gone?");
    wait(cx, |cx| was_notified(cx, "Removed gone"));
    assert!(!gone.has_file() && docs.has_file());
}

#[gpui::test]
fn a_removal_that_fails_says_why_and_does_not_ask_again(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let proxy = Proxy::new(&harness);
    let fix = harness.titled("Fix the parser");
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    record_notifications(cx);
    select(&store, cx, fix.id());
    proxy.fail(Some("DELETE"));
    ask(&store, cx, &fix.cwd);
    confirm(cx, "Remove fix-parser?");
    wait(cx, |cx| was_notified(cx, "git failed:\nno luck"));
    asks_nothing(cx);
    assert!(exists(&fix.cwd) && fix.has_file());
    assert!(store.read_with(cx, |store, _| store.is_open(fix.id()) && store.is_idle()));
    proxy.fail(None);

    // Removed by another client while it is asked about.
    ask(&store, cx, &fix.cwd);
    block_on(harness.api.remove_worktree(&fix.cwd, false)).unwrap();
    run_until(&store, cx, |store| store.closed.is_some());
    confirm(cx, "Remove fix-parser?");
    wait(cx, |cx| was_notified(cx, "Removed fix-parser"));
    for title in ["Plan the release", "Write the docs", "Set up the repository"] {
        assert!(exists(&harness.titled(title).cwd) && harness.titled(title).has_file());
    }
}

#[gpui::test]
fn the_conversation_of_a_removed_worktree_cannot_be_reopened(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let proxy = Proxy::new(&harness);
    let [main, fix] = ["Plan the release", "Fix the parser"].map(|title| harness.titled(title));
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    select(&store, cx, fix.id());
    // The answer comes ahead of what the stream says.
    proxy.stall_after(Some("\"type\":\"sidebar\""));
    block_on(harness.api.patch_sidebar(&SidebarPatch::collapse(&main.cwd, true))).unwrap();
    run_until(&store, cx, |_| proxy.is_stalled());
    ask(&store, cx, &fix.cwd);
    confirm(cx, "Remove fix-parser?");
    run_until(&store, cx, |store| store.closed.is_some() && store.is_idle());
    let offers = |cx: &mut VisualTestContext| shows(cx, "Conversation closed") && shows(cx, "Reopen");
    assert!(shows(cx, "Conversation closed") && !offers(cx));
    assert!(store.read_with(cx, |store, _| store.sessions.contains_key(&fix.session_file)));
    proxy.stall_after(None);
    run_until(&store, cx, |store| {
        !store.can_reopen()
            && !store.agents.contains_key(fix.id())
            && !store.sessions.contains_key(&fix.session_file)
    });
    assert!(shows(cx, "Conversation closed") && !offers(cx));
}

#[gpui::test]
fn a_worktree_can_have_any_name_and_its_path_is_whole(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let [main, container] = ["Plan the release", "Set up the repository"].map(|title| harness.titled(title));
    let (store, cx) = open_listed(harness.api.clone(), cx);
    record_notifications(cx);
    let names = [
        ("safe\u{202e}gnp", "Remove safe\\u{202e}gnp?".to_owned()),
        ("two\nlines", "Remove two\\u{a}lines?".to_owned()),
        ("fix-parser main", "Remove fix-parser main?".to_owned()),
        (&"\u{202e}W".repeat(60), format!("Remove {}…?", &"\\u{202e}W".repeat(18)[..160])),
    ];
    for (ix, (name, title)) in names.into_iter().enumerate() {
        let path = format!("{}/{name}", container.cwd);
        main.git(&["worktree", "add", "-q", "-b", &format!("b{ix}"), &path, "origin/main"]);
        ask(&store, cx, &path);
        can_confirm(cx, &title);
        let shown = text_of(&path.replace('\u{202e}', "\\u{202e}").replace('\n', "\\u{a}"));
        assert!(shows(cx, &shown));
        // In the smallest window it scrolls, and its buttons stay.
        cx.simulate_resize(size(px(800.), px(600.)));
        cx.run_until_parked();
        let (surface, button) = cx.update(|window, cx| {
            window.render_frame(cx);
            (window.find("surface").bounds(), window.find("confirm").bounds())
        });
        assert!(surface.contains(&button.center()) && surface.bottom() <= px(600.), "{surface:?} {button:?}");
        click_confirm(cx);
        wait(cx, |_| !exists(&path));
        run_until(&store, cx, Store::is_idle);
        assert!(exists(&harness.titled("Fix the parser").cwd) && exists(&main.cwd));
        assert!(branches(&harness).contains(&format!("b{ix}")));
        asks_nothing(cx);
    }
}

// ---------------------------------------------------------------------------
// The dialog that makes one

fn open_new(store: &Entity<Store>, cx: &mut VisualTestContext, repo: &str) {
    // The one before can be on its way out.
    wait(cx, |cx| !shows(cx, "Create worktree"));
    cx.update(|window, cx| worktree_dialogs::open_new(repo.to_owned(), "p-1".into(), store, window, cx));
    wait(cx, |cx| shows(cx, "Create worktree"));
}

/// What a field has, and what it says without it.
fn field(cx: &mut VisualTestContext, label: &str) -> (String, String) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        let field = window.find_by_label(label);
        let text = |text: Option<&str>| text.unwrap_or_default().to_owned();
        (text(field.value()), text(field.placeholder()))
    })
}

/// The label of the button that makes it, and whether it is off.
fn create(cx: &mut VisualTestContext) -> (String, bool) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        let button = window.find("create");
        (button.label().unwrap_or_default().to_owned(), button.disabled() == Some(true))
    })
}

#[gpui::test]
fn a_worktree_is_made_and_its_conversation_shown(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let proxy = Proxy::new(&harness);
    let repo = &harness.titled("Set up the repository").cwd;
    let main = harness.titled("Plan the release");
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    select(&store, cx, main.id());
    open_new(&store, cx, repo);
    assert_eq!(field(cx, "Branch").1, "Same as the name");
    assert_eq!(create(cx), ("Create worktree".into(), true));

    // What can't be a name isn't sent.
    for (name, problem) in [
        ("a/b", "The name is a single folder: no “/”."),
        (".git", "The name can't start with “.”."),
        ("  ", ""),
    ] {
        press(cx, "cmd-a backspace");
        type_text(cx, name);
        assert!(problem.is_empty() || shows(cx, problem));
        press(cx, "enter");
        assert!(create(cx).1);
    }

    // What the server refuses is told until something is typed.
    press(cx, "cmd-a");
    type_text(cx, "docs");
    assert_eq!(field(cx, "Branch").1, "docs");
    press(cx, "enter");
    let refusal = format!("{repo}/docs already exists");
    wait(cx, |cx| shows(cx, &refusal));
    assert_eq!(create(cx), ("Create worktree".into(), false));
    type_text(cx, "-2");
    assert!(!shows(cx, &refusal));

    // Once it is on its way it stays, and is sent once.
    press(cx, "tab");
    type_text(cx, " qa/docs ");
    proxy.hold(Some("docs-2"));
    press(cx, "enter enter escape");
    wait(cx, |cx| create(cx) == ("Fetching…".into(), true));
    assert!(comes_to_rest(cx));
    click(cx, "Close");
    press(cx, "escape enter");
    assert!(shows(cx, "Fetching…"));
    proxy.hold(None);
    let made = format!("{repo}/docs-2");
    run_until(&store, cx, |store| store.open_agent().is_some_and(|agent| agent.cwd == made));
    wait(cx, |cx| !has_dialog(cx));
    let sent = |name: &str, branch: &str| {
        format!("POST /api/worktrees {{\"repo\":\"{repo}\",\"name\":\"{name}\"{branch}}}")
    };
    let expected = [sent("docs", ""), sent("docs-2", ",\"branch\":\"qa/docs\"")];
    assert_eq!(proxy.requests("POST /api/worktrees"), expected);
    assert!(branches(&harness).contains(&"qa/docs".to_owned()) && exists(&made));
    assert!(
        !store.read_with(cx, |store, cx| {
            store.review.read(cx).of(&store.open_agent().unwrap().id).pane_open
        })
    );

    // Empty the next time.
    open_new(&store, cx, repo);
    assert_eq!((field(cx, "Name").0, field(cx, "Branch").0), (String::new(), String::new()));
    type_text(cx, "half-typed");
    press(cx, "escape");
    wait(cx, |cx| !has_dialog(cx));
    open_new(&store, cx, repo);
    assert_eq!(field(cx, "Name").0, "");
}

#[gpui::test]
fn a_worktree_does_not_take_the_place_of_a_conversation_opened_meanwhile(cx: &mut TestAppContext) {
    let harness = Harness::start(&["layout"]);
    let proxy = Proxy::new(&harness);
    let repo = &harness.titled("Set up the repository").cwd;
    let fix = harness.titled("Fix the parser");
    let (store, cx) = open_listed(proxy.api.clone(), cx);
    open_new(&store, cx, repo);
    type_text(cx, "new");
    proxy.hold_answers(Some("POST /api/worktrees"));
    press(cx, "enter");
    // As by a click on a notification.
    select(&store, cx, fix.id());
    let made = format!("{repo}/new");
    run_until(&store, cx, |store| store.agents.values().any(|agent| agent.cwd == made));
    proxy.hold_answers(None);
    wait(cx, |cx| !has_dialog(cx));
    assert!(store.read_with(cx, |store, _| store.is_open(fix.id())));
}
