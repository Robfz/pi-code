//! Dialogs, the agent's states and extension UI in the window.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write, copy};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gpui_kit::component::WindowExt as _;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{App, TestAppContext, VisualTestContext, Window};
use pi_code_client::api::Api;
use serde_json::{Value, json};

use super::harness::Harness;
use super::*;

/// The harness's server behind a proxy that keeps the dialog answers it passes on.
struct Wire {
    api: Api,
    answers: Arc<Mutex<Vec<Value>>>,
    /// Hangs up on answers instead of passing them on.
    down: Arc<AtomicBool>,
}

impl Wire {
    fn new(harness: &Harness) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let wire = Self { api: Api::new(&url), answers: Arc::default(), down: Arc::default() };
        let (server, answers, down) = (harness.url.clone(), wire.answers.clone(), wire.down.clone());
        thread::spawn(move || {
            for client in listener.incoming() {
                let (url, server) = (url.clone(), server.clone());
                let (answers, down) = (answers.clone(), down.clone());
                thread::spawn(move || pass_on(client.unwrap(), &url, &server, &answers, &down));
            }
        });
        wire
    }

    fn answers(&self) -> Vec<Value> {
        let answers = self.answers.lock().unwrap();
        let without_id = |answer: &Value| {
            let mut answer = answer.clone();
            answer.as_object_mut().unwrap().remove("id");
            answer
        };
        answers.iter().map(without_id).collect()
    }
}

/// One request per connection, as `Api` makes them.
fn pass_on(client: TcpStream, url: &str, server: &str, answers: &Mutex<Vec<Value>>, down: &AtomicBool) {
    let mut reader = BufReader::new(&client);
    let mut head = String::new();
    while !head.ends_with("\r\n\r\n") {
        if reader.read_line(&mut head).unwrap() == 0 {
            return;
        }
    }
    let length = head.lines().find_map(|line| {
        let (name, value) = line.split_once(": ")?;
        name.eq_ignore_ascii_case("content-length").then(|| value.parse().unwrap())
    });
    let mut body = vec![0; length.unwrap_or(0)];
    reader.read_exact(&mut body).unwrap();
    if head.contains("/ui-responses ") {
        if down.load(Ordering::Relaxed) {
            return;
        }
        answers.lock().unwrap().push(serde_json::from_slice(&body).unwrap());
    }
    // The server checks `Host` and `Origin` against its own address.
    let address = |url: &str| url.trim_start_matches("http://").to_owned();
    let mut upstream = TcpStream::connect(address(server).replace("localhost", "127.0.0.1")).unwrap();
    upstream.write_all(head.replace(&address(url), &address(server)).as_bytes()).unwrap();
    upstream.write_all(&body).unwrap();
    let _ = copy(&mut upstream, &mut &client);
}

/// Draws the window until it is as `expected`.
fn draw_until(cx: &mut VisualTestContext, expected: impl Fn(&mut Window, &mut App) -> bool) {
    let start = Instant::now();
    loop {
        cx.run_until_parked();
        let done = cx.update(|window, cx| {
            window.render_frame(cx);
            expected(window, cx)
        });
        if done {
            return;
        }
        assert!(start.elapsed() < TIMEOUT, "timed out");
        thread::sleep(Duration::from_millis(5));
        cx.executor().advance_clock(Duration::from_millis(16));
    }
}

fn has(window: &Window, label: &str) -> bool {
    !window.find_all_by_label(label).is_empty()
}

/// Draws until the dialog titled `title` is there and takes answers.
fn dialog(cx: &mut VisualTestContext, title: &str) {
    draw_until(cx, |window, _| {
        let shown = window.try_find("dialog").is_some_and(|dialog| dialog.label() == Some(title));
        shown && window.within("dialog").find("close").disabled() != Some(true)
    });
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.update(|window, cx| {
        for key in keys.split(' ') {
            window.press(key, cx);
        }
    });
}

fn click(cx: &mut VisualTestContext, id: &'static str) {
    cx.update(|window, cx| window.click(id, cx));
}

fn toasts(cx: &mut VisualTestContext) -> usize {
    cx.update(|window, cx| window.notifications(cx).len())
}

fn no_dialog(window: &mut Window, _: &mut App) -> bool {
    window.try_find("dialog").is_none()
}

#[gpui::test]
fn every_recorded_dialog_is_answered(cx: &mut TestAppContext) {
    let harness = Harness::start(&["extension-dialog"]);
    let wire = Wire::new(&harness);
    let conversation = &harness.conversations[0];
    let (store, cx) = open_window_on(wire.api.clone(), cx);
    select(&store, cx, conversation.id());
    drop(harness.api.prompt(conversation.id(), conversation.prompt(), &[], None));

    dialog(cx, "S0 pick a fruit");
    assert_eq!(toasts(cx), 2);
    cx.update(|window, _| {
        assert!(has(window, "🔌 MCP: 2 servers enabled") && has(window, "s0 status text"));
        assert!(has(window, "s0 widget line 1\ns0 widget line 2") && has(window, "s0 below"));
        let bounds = |label: &str| window.find_by_label(label).bounds();
        let dialog = window.find("dialog").bounds();
        assert!(bounds("s0 widget line 1\ns0 widget line 2").bottom() <= dialog.top());
        assert!(bounds("s0 below").top() >= dialog.bottom());
    });
    assert_eq!(cx.window_title().as_deref(), Some("s0 title"));
    press(cx, "down enter");

    dialog(cx, "S0 confirm?");
    press(cx, "right enter");

    dialog(cx, "S0 input");
    cx.update(|window, cx| window.input("hello", cx));
    press(cx, "enter");

    dialog(cx, "S0 editor");
    press(cx, "escape");

    // Nobody answers this one: it expires after 1.5 s.
    dialog(cx, "S0 timeout select");
    cx.update(|window, _| assert!(window.try_find("countdown").is_some()));
    draw_until(cx, no_dialog);
    assert_eq!(
        wire.answers(),
        [
            json!({ "value": "banana" }),
            json!({ "confirmed": true }),
            json!({ "value": "hello" }),
            json!({ "cancelled": true }),
        ]
    );
    // The command is done: its result is a notice, its status and widgets are gone.
    assert_eq!(toasts(cx), 3);
    cx.update(|window, _| assert!(!has(window, "s0 status text") && !has(window, "s0 below")));
}

#[gpui::test]
fn dialogs_wait_in_order_and_an_answer_can_be_sent_again(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/dialogs.jsonl", "history"]);
    let wire = Wire::new(&harness);
    let conversation = &harness.conversations[0];
    drop(harness.api.prompt(conversation.id(), conversation.prompt(), &[], None));
    harness.wait_for(conversation.id(), |s| s.live.dialogs.len() == 4);
    let (store, cx) = open_window_on(wire.api.clone(), cx);
    select(&store, cx, conversation.id());

    dialog(cx, "Which environment?");
    assert_eq!(toasts(cx), 0, "the snapshot's notices are history");
    cx.update(|window, _| assert!(has(window, "3 more waiting")));

    // Unanswered, it is there again when the conversation is.
    select(&store, cx, harness.conversations[1].id());
    draw_until(cx, no_dialog);
    select(&store, cx, conversation.id());
    dialog(cx, "Which environment?");

    wire.down.store(true, Ordering::Relaxed);
    press(cx, "2");
    draw_until(cx, |window, cx| window.notifications(cx).len() == 1);
    dialog(cx, "Which environment?");
    wire.down.store(false, Ordering::Relaxed);
    press(cx, "2");

    dialog(cx, "Run the migrations?");
    cx.update(|window, _| assert!(has(window, "2 more waiting")));
    click(cx, "no");

    dialog(cx, "Release name");
    click(cx, "cancel");

    dialog(cx, "Release notes");
    cx.update(|window, cx| {
        assert!(window.find_all("waiting").is_empty());
        window.press("cmd-down", cx);
        window.input("Faster", cx);
        window.click("submit", cx);
    });
    draw_until(cx, no_dialog);
    assert_eq!(
        wire.answers(),
        [
            json!({ "value": "production" }),
            json!({ "confirmed": false }),
            json!({ "cancelled": true }),
            json!({ "value": "## Changes\n\n- Faster" }),
        ]
    );
}

#[gpui::test]
fn a_project_is_trusted_and_an_exited_agent_restarted(cx: &mut TestAppContext) {
    let harness = Harness::start(&["history"]);
    let projects = harness.conversations[0].cwd.rsplit_once('/').unwrap().0;
    let cwd = format!("{projects}/untrusted");
    fs::create_dir_all(format!("{cwd}/.pi")).unwrap();
    fs::write(format!("{cwd}/.pi/settings.json"), "{}").unwrap();
    let agent = futures_lite::future::block_on(harness.api.open_agent(&cwd)).unwrap();

    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, &agent.id);
    draw_until(cx, |window, _| window.try_find("trust-prompt").is_some());
    // Only its buttons answer.
    press(cx, "escape");
    cx.update(|window, cx| window.click("trust", cx));

    // The harness has no fixture for the folder, so pi exits.
    draw_until(cx, |window, _| has(window, "pi exited with code 1"));
    let agent_info = |store: &Store| store.session().unwrap().agent.clone();
    let exited = store.read_with(cx, |store, _| agent_info(store));
    assert!(exited.stderr_tail.iter().any(|line| line.contains("no fixture")), "{:?}", exited.stderr_tail);

    // Now it has one.
    let control = json!({ "fixture": fixture("dev/dialogs.jsonl"), "speed": 0 });
    fs::write(format!("{projects}/../../control/untrusted.json"), control.to_string()).unwrap();
    click(cx, "restart");
    // Real pi would have saved the decision: the fake one is asked about again.
    draw_until(cx, |window, _| window.try_find("trust-prompt").is_some());
    click(cx, "decline");
    run_until(&store, cx, |store| store.session().is_some_and(|s| s.agent.status == "ready"));
    draw_until(cx, |window, _| window.try_find("exited").is_none() && window.try_find("starting").is_none());
}

fn fixture(path: &str) -> String {
    format!("{}/{path}", env!("CARGO_MANIFEST_DIR"))
}

#[gpui::test]
fn retry_error_and_compaction(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/run-states.jsonl"]);
    let (api, id) = (&harness.api, harness.conversations[0].id());
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, id);

    send_prompt(&store, cx, id);
    draw_until(cx, |window, _| has(window, "Retrying 2/3 · 529 Overloaded"));
    cx.update(|window, _| assert!(window.try_find("countdown").is_some()));
    drop(api.abort(id));
    let failed = |window: &mut Window| window.try_find("run-error").is_some();
    draw_until(cx, |window, _| failed(window) && window.try_find("live-status").is_none());

    drop(api.compact(id, None));
    draw_until(cx, |window, _| has(window, "Compacting context") && !failed(window));
    drop(api.abort(id));
    draw_until(cx, |window, _| window.try_find("live-status").is_none());
}
