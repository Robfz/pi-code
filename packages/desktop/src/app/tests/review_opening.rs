//! What opens the review of a conversation, and what the store tells of its pull requests and its folder.

use std::cell::RefCell;
use std::rc::Rc;

use futures_lite::future::block_on;
use gpui_kit::Subscription;
use gpui_kit::component::WindowExt as _;
use pi_code_client::protocol::{Git, PrAttachment};
use pi_code_client::refs::CodeRef;

use super::proxy::Proxy;
use super::*;
use crate::review::{OpenFailed, OpenFile, ReviewState, Tab};
use crate::store::{PrsChanged, ReviewStale, Switched};

/// What the store and the review told since it was last taken.
#[derive(Clone, Default)]
struct Told(Rc<RefCell<Vec<String>>>);

impl Told {
    fn listen(store: &Entity<Store>, cx: &mut VisualTestContext) -> (Self, [Subscription; 4]) {
        let told = Self::default();
        let tell = || {
            let told = told.clone();
            move |what: String| told.0.borrow_mut().push(what)
        };
        let [switched, prs, stale, failed] = [tell(), tell(), tell(), tell()];
        let listening = cx.update(|_, cx| {
            let review = store.read(cx).review.clone();
            [
                cx.subscribe(store, move |_, _: &Switched, _| switched("switched".into())),
                cx.subscribe(store, move |_, _: &PrsChanged, _| prs("prs".into())),
                cx.subscribe(store, move |_, ReviewStale { agent }, _| stale(format!("stale {agent}"))),
                cx.subscribe(&review, move |_, OpenFailed(error), _| failed(error.clone())),
            ]
        });
        (told, listening)
    }

    fn take(&self) -> Vec<String> {
        self.0.take()
    }

    fn has(&self, what: &str) -> bool {
        self.0.borrow().iter().any(|told| told == what)
    }
}

fn review(store: &Entity<Store>, cx: &mut VisualTestContext, id: &str) -> ReviewState {
    store.read_with(cx, |store, cx| store.review.read(cx).of(id).clone())
}

/// The tab that the pane of the open conversation shows, or None while it is closed.
fn shown(store: &Entity<Store>, cx: &mut VisualTestContext) -> Option<Tab> {
    store.read_with(cx, |store, cx| {
        let review = store.review.read(cx).of(&store.conversation.as_ref()?.agent_id);
        review.pane_open.then(|| review.tab_of(store.open_prs(), true))
    })
}

fn numbers(store: &Store) -> Vec<u32> {
    store.open_prs().iter().map(|pr| pr.number).collect()
}

/// Runs the app until nothing is being opened in the conversation.
#[track_caller]
fn wait_opened(store: &Entity<Store>, cx: &mut VisualTestContext, id: &str) {
    wait(cx, |cx| review(store, cx, id).opening.is_empty());
}

/// The numbers of the pull requests that the server was asked to open.
fn asked(proxy: &Proxy) -> Vec<String> {
    let number = |request: String| request.rsplit_once(':').unwrap().1.trim_end_matches('}').to_owned();
    proxy.requests("/prs {\"number\"").into_iter().map(number).collect()
}

#[gpui::test]
fn the_review_is_stale_after_a_snapshot_and_whenever_git_was_read(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review", "history"]);
    let [id, other] = [0, 1].map(|ix| harness.conversations[ix].id());
    for id in [id, other] {
        harness.wait_for(id, |s| s.git_status.status().is_some());
    }
    let (store, cx) = open_window(&harness, cx);
    let (told, _listening) = Told::listen(&store, cx);
    let stale = format!("stale {id}");
    select(&store, cx, id);
    assert_eq!(told.take(), ["switched".to_owned(), stale.clone()]);
    let git = |store: &Store| match &store.session().unwrap().git_status {
        Git::Repository(status) => (status.branch.clone(), status.dirty, status.repo.clone()),
        other => panic!("{other:?}"),
    };
    let before = store.read_with(cx, |store, _| git(store));

    // The status is the same after the run.
    send_prompt(&store, cx, id);
    run_until(&store, cx, |_| told.has(&stale));
    assert_eq!(store.read_with(cx, |store, _| git(store)), before);
    select(&store, cx, other);
    assert!(told.has(&format!("stale {other}")));
}

#[gpui::test]
fn a_reference_opens_its_lines_in_the_pane(cx: &mut TestAppContext) {
    let harness = Harness::start(&["history"]);
    let id = harness.conversations[0].id();
    let (store, cx) = open_window(&harness, cx);
    let lines =
        |rev: Option<&str>| CodeRef { path: "src/a.ts".into(), start: 3, end: 4, rev: rev.map(Into::into) };
    store.update(cx, |store, cx| store.open_reference(lines(None), cx));
    assert_eq!(review(&store, cx, id), ReviewState::default(), "no conversation is open");

    select(&store, cx, id);
    store.update(cx, |store, cx| store.open_reference(lines(Some("3f2a9c1")), cx));
    assert_eq!(shown(&store, cx), Some(Tab::Files));
    let OpenFile { path, rev, target } = review(&store, cx, id).files.open.unwrap();
    assert_eq!((path.as_str(), rev.as_deref()), ("src/a.ts", Some("3f2a9c1")));
    assert_eq!(target.map(|target| (target.start, target.end)), Some((3, 4)));
    store.update(cx, |store, cx| store.open_changes(cx));
    assert_eq!(shown(&store, cx), Some(Tab::Changes));
}

#[gpui::test]
fn a_pull_request_shows_at_once_and_opens_meanwhile(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let proxy = Proxy::new(&harness);
    let id = harness.conversations[0].id();
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    let (told, _listening) = Told::listen(&store, cx);
    select(&store, cx, id);
    told.take();

    proxy.hold(Some("\"number\":7"));
    let open = |cx: &mut VisualTestContext, number| {
        store.update(cx, |store, cx| store.open_pr(number, cx));
    };
    open(cx, 7);
    assert_eq!(review(&store, cx, id).opening, [7]);
    assert_eq!(shown(&store, cx), Some(Tab::Pr(7)));
    open(cx, 7);
    proxy.hold(None);
    wait_opened(&store, cx, id);
    assert_eq!(store.read_with(cx, |store, _| numbers(store)), [7]);
    assert_eq!(shown(&store, cx), Some(Tab::Pr(7)));
    open(cx, 7);
    assert_eq!(asked(&proxy), ["7"], "asked for once");

    // An issue's number: the reason shows, and the tab goes.
    open(cx, 5);
    assert_eq!(shown(&store, cx), Some(Tab::Pr(5)));
    wait_opened(&store, cx, id);
    assert_eq!(shown(&store, cx), Some(Tab::Changes));
    let failure = "Couldn't open #5: gh pr view 5 --repo octo/repo: no such pull request";
    assert_eq!(told.take(), ["prs", failure], "the frame lists the same one");
    assert_eq!(cx.update(|window, cx| window.notifications(cx).len()), 1);

    // Closed anywhere, it leaves the conversation.
    open(cx, 7);
    block_on(harness.api.close_pr(id, 7)).unwrap();
    run_until(&store, cx, |store| store.open_prs().is_empty());
    assert_eq!((shown(&store, cx), told.take()), (Some(Tab::Changes), vec!["prs".to_owned()]));
}

#[gpui::test]
fn an_opened_pull_request_is_added_unless_the_stream_listed_it(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let id = harness.conversations[0].id();
    let (store, cx) = open_window(&harness, cx);
    let (told, _listening) = Told::listen(&store, cx);
    select(&store, cx, id);
    block_on(harness.api.open_pr(id, 7)).unwrap();
    run_until(&store, cx, |store| numbers(store) == [7]);
    told.take();
    let mut add = |file: &str, number| {
        store.update(cx, |store, cx| {
            let pr = PrAttachment { number, title: "Late".into(), ..store.open_prs()[0].clone() };
            store.add_pr(file, pr, cx);
        });
        (store.read_with(cx, |store, _| numbers(store)), told.take())
    };
    let session = harness.snapshot(id).agent.session_file.unwrap();
    assert_eq!(add(&session, 7), (vec![7], vec![]));
    assert_eq!(add("/another/session.jsonl", 8), (vec![7], vec![]));
    assert_eq!(add(&session, 8), (vec![7, 8], vec!["prs".to_owned()]));
    assert_eq!(store.read_with(cx, |store, _| store.open_prs()[0].title.clone()), "Speed up the parser");
}

#[gpui::test]
fn the_pull_requests_of_a_sent_message_open_in_turn(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let proxy = Proxy::new(&harness);
    let id = harness.conversations[0].id();
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    let (told, _listening) = Told::listen(&store, cx);
    select(&store, cx, id);
    told.take();
    let send = |cx: &mut VisualTestContext, numbers: &[u32]| {
        store.update(cx, |store, cx| {
            let session = store.session_file(id).map(str::to_owned);
            store.open_sent_prs(id.to_owned(), session, numbers.to_vec(), true, cx);
        });
    };

    send(cx, &[]);
    assert_eq!(shown(&store, cx), None);

    // The last one isn't a pull request: the one before is shown.
    proxy.hold(Some("\"number\":5"));
    send(cx, &[7, 8, 5]);
    assert_eq!((review(&store, cx, id).opening, shown(&store, cx)), (vec![7, 8, 5], Some(Tab::Pr(5))));
    wait(cx, |cx| review(&store, cx, id).opening == [5]);
    assert_eq!(store.read_with(cx, |store, _| numbers(store)), [7, 8]);
    assert_eq!(shown(&store, cx), Some(Tab::Pr(5)));
    proxy.hold(None);
    wait_opened(&store, cx, id);
    wait(cx, |cx| shown(&store, cx) == Some(Tab::Pr(8)));

    // Another tab was picked meanwhile.
    proxy.hold(Some("\"number\":5"));
    send(cx, &[7, 5]);
    store.update(cx, |store, cx| store.open_changes(cx));
    proxy.hold(None);
    wait_opened(&store, cx, id);
    cx.run_until_parked();
    assert_eq!(shown(&store, cx), Some(Tab::Changes));

    // What fails for one would fail for the others.
    harness.conversations[0].git(&["remote", "remove", "origin"]);
    let before = asked(&proxy).len();
    send(cx, &[9, 7]);
    wait_opened(&store, cx, id);
    assert_eq!(asked(&proxy)[before..], ["9"]);
    assert!(told.take().iter().all(|told| told == "prs"), "no failure shows");
}

#[gpui::test]
fn opening_ends_when_the_agent_moves_to_another_session(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review:dev/session.jsonl"]);
    let proxy = Proxy::new(&harness);
    let id = harness.conversations[0].id();
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    select(&store, cx, id);
    let session = store.read_with(cx, |store, _| store.session_file(id).map(str::to_owned));
    proxy.hold(Some("\"number\":7"));
    store.update(cx, |store, cx| store.open_sent_prs(id.to_owned(), session.clone(), vec![7, 9], true, cx));

    let messages = block_on(harness.api.fork_messages(id)).unwrap();
    block_on(harness.api.fork(id, &messages.last().unwrap().entry_id)).unwrap();
    run_until(&store, cx, |store| store.session_file(id) != session.as_deref());
    proxy.hold(None);
    wait_opened(&store, cx, id);
    assert_eq!(asked(&proxy), ["7"]);
    // The server opened it in the session it found, and says so.
    run_until(&store, cx, |store| numbers(store) == [7]);
    assert_eq!(shown(&store, cx), Some(Tab::Changes));
    // Not in the one it was asked for.
    store.update(cx, |store, _| {
        store.conversation.as_mut().unwrap().session.as_mut().unwrap().agent.session_file = session;
        assert!(numbers(store).is_empty());
    });
}

#[gpui::test]
fn new_commits_are_looked_for_when_a_conversation_shows_pull_requests(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review", "history"]);
    let [id, other] = [0, 1].map(|ix| harness.conversations[ix].id());
    let proxy = Proxy::new(&harness);
    let polls = || proxy.requests("/prs/poll").len();
    block_on(harness.api.open_pr(id, 7)).unwrap();
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    run_until(&store, cx, |store| store.agents.len() == 2);
    select(&store, cx, other);
    assert!(store.read_with(cx, |store, _| store.open_prs().is_empty()));

    harness.conversations[0].push_to_pr(7);
    let is_outdated = |store: &Store| store.open_prs().iter().any(|pr| pr.is_outdated());
    select(&store, cx, id);
    run_until(&store, cx, is_outdated);
    assert_eq!(polls(), 1);
    select(&store, cx, other);
    select(&store, cx, id);
    run_until(&store, cx, |_| polls() == 2);
    assert!(proxy.requests("/prs/poll").iter().all(|request| request.contains(id)));
}

#[gpui::test]
fn the_review_of_a_closed_conversation_is_forgotten(cx: &mut TestAppContext) {
    let harness = Harness::start(&["history"]);
    let id = harness.conversations[0].id();
    let proxy = Proxy::new(&harness);
    proxy.hold_streams(true);
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    store.update(cx, |store, cx| {
        store.review.update(cx, |review, cx| {
            review.open_pane(id, None, cx);
            review.open_pane("gone", None, cx);
        });
    });
    proxy.hold_streams(false);
    run_until(&store, cx, |store| store.agents.contains_key(id));
    assert!(review(&store, cx, id).pane_open && !review(&store, cx, "gone").pane_open);
}
