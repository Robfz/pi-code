//! The composer, typed into and clicked in the headless window, against a real server with fake pi.

use std::fs;
use std::io::{self, BufRead as _, BufReader, Cursor, Read as _, Write as _};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use futures_lite::future::block_on;
use gpui_kit::component::WindowExt as _;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    ClipboardItem, Entity, ExternalPaths, FileDropEvent, Image, ImageFormat, TestAppContext,
    VisualTestContext, point, px,
};
use image::{DynamicImage, RgbImage};
use pi_code_client::api::Api;
use serde_json::{Value, json};

use super::harness::Harness;
use super::{TIMEOUT, open_window, open_window_on, run_until, select, send_prompt};
use crate::drafts::Draft;
use crate::store::Store;
use crate::views::RENDERS;

/// Passes requests on to the server, and keeps the pi commands among them.
struct Recorder {
    api: Api,
    commands: Arc<Mutex<Vec<Value>>>,
}

impl Recorder {
    fn new(harness: &Harness) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let server = harness.api.base().trim_start_matches("http://").to_owned();
        let api = Api::new(&format!("http://{address}"));
        let commands: Arc<Mutex<Vec<Value>>> = Arc::default();
        let recorded = commands.clone();
        thread::spawn(move || {
            for client in listener.incoming().map_while(Result::ok) {
                let (address, server, recorded) = (address.clone(), server.clone(), recorded.clone());
                thread::spawn(move || pass_on(client, &address, &server, &recorded));
            }
        });
        Self { api, commands }
    }

    /// The commands sent so far, in order, without queries.
    fn commands(&self) -> Vec<Value> {
        self.commands.lock().unwrap().clone()
    }
}

/// Passes one request to the server, under the server's own address: it refuses others.
fn pass_on(mut client: TcpStream, address: &str, server: &str, recorded: &Mutex<Vec<Value>>) {
    let mut reader = BufReader::new(client.try_clone().unwrap());
    let (mut head, mut length) = (String::new(), 0);
    while !head.ends_with("\r\n\r\n") {
        let start = head.len();
        if reader.read_line(&mut head).unwrap_or(0) == 0 {
            return;
        }
        if let Some(value) = head[start..].to_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap();
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    if head.lines().next().unwrap().contains("/rpc ") {
        let command: Value = serde_json::from_slice(&body).unwrap();
        if !command["type"].as_str().unwrap().starts_with("get_") {
            recorded.lock().unwrap().push(command);
        }
    }
    let mut server_side = TcpStream::connect(server).unwrap();
    server_side.write_all(head.replace(address, server).as_bytes()).unwrap();
    server_side.write_all(&body).unwrap();
    // Ends with either side.
    let _ = io::copy(&mut server_side, &mut client);
    let _ = client.shutdown(Shutdown::Both);
}

fn type_text(cx: &mut VisualTestContext, text: &str) {
    cx.update(|window, cx| window.input(text, cx));
    cx.run_until_parked();
}

fn press(cx: &mut VisualTestContext, key: &str) {
    cx.update(|window, cx| window.press(key, cx));
    cx.run_until_parked();
}

fn click(cx: &mut VisualTestContext, id: &'static str) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    });
    cx.run_until_parked();
}

/// Whether a control with the accessible name is on screen.
fn shows(cx: &mut VisualTestContext, label: &str) -> bool {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.try_find_by_label(label).is_some()
    })
}

/// Runs the app until `done`.
fn wait(cx: &mut VisualTestContext, mut done: impl FnMut(&mut VisualTestContext) -> bool) {
    let start = Instant::now();
    loop {
        cx.run_until_parked();
        if done(cx) {
            return;
        }
        assert!(start.elapsed() < TIMEOUT, "timed out");
        thread::sleep(Duration::from_millis(5));
        cx.executor().advance_clock(Duration::from_millis(16));
    }
}

/// The open conversation's draft.
fn draft(store: &Entity<Store>, cx: &mut VisualTestContext) -> Draft {
    store.read_with(cx, |store, cx| {
        let agent = &store.conversation.as_ref().unwrap().agent_id;
        store.drafts.read(cx).get(agent).cloned().unwrap_or_default()
    })
}

fn wait_for_attachments(store: &Entity<Store>, cx: &mut VisualTestContext, count: usize) {
    wait(cx, |cx| draft(store, cx).attachments.len() == count);
}

/// What the input shows, which is also the draft.
fn text(store: &Entity<Store>, cx: &mut VisualTestContext) -> String {
    let shown = cx.update(|window, cx| {
        window.render_frame(cx);
        window.find_by_label("Message").value().unwrap_or_default().to_string()
    });
    assert_eq!(draft(store, cx).text, shown);
    shown
}

fn is_running(store: &Store) -> bool {
    store.session().is_some_and(|session| session.live.run.active)
}

fn png() -> Vec<u8> {
    let mut bytes = Vec::new();
    let image = DynamicImage::from(RgbImage::from_pixel(8, 4, image::Rgb([200, 30, 30])));
    image.write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
    bytes
}

fn paste_image(cx: &mut VisualTestContext) {
    let image = Image::from_bytes(ImageFormat::Png, png());
    cx.write_to_clipboard(ClipboardItem::new_image(&image));
    press(cx, "secondary-v");
}

#[gpui::test]
fn a_run_is_steered_queued_on_and_taken_back(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/composer.jsonl"]);
    let recorder = Recorder::new(&harness);
    let (store, cx) = open_window_on(recorder.api.clone(), cx);
    // Opening the conversation focuses the input.
    select(&store, cx, harness.conversations[0].id());

    press(cx, "enter");
    type_text(cx, "Why is");
    press(cx, "shift-enter");
    type_text(cx, "the build slow?");
    assert_eq!(text(&store, cx), "Why is\nthe build slow?");
    press(cx, "enter");
    assert_eq!(text(&store, cx), "");
    run_until(&store, cx, is_running);
    assert!(shows(cx, "Stop (Esc)") && !shows(cx, "Send") && !shows(cx, "Queue"));

    type_text(cx, "Look at the tests first.");
    assert!(shows(cx, "Steer — send now") && shows(cx, "Queue") && !shows(cx, "Stop (Esc)"));
    press(cx, "enter");
    run_until(&store, cx, |store| store.session().unwrap().live.queue.steering.len() == 1);
    type_text(cx, "Then write it up.");
    press(cx, "alt-enter");
    run_until(&store, cx, |store| store.session().unwrap().live.queue.follow_up.len() == 1);

    type_text(cx, "And one more thing");
    click(cx, "stop-and-edit");
    run_until(&store, cx, |store| !is_running(store));
    let taken_back = "Look at the tests first.\n\nThen write it up.\n\nAnd one more thing";
    assert_eq!(text(&store, cx), taken_back);
    assert!(shows(cx, "Send") && !shows(cx, "Stop & edit"));
    let sent = [
        json!({ "type": "prompt", "message": "Why is\nthe build slow?" }),
        json!({ "type": "prompt", "message": "Look at the tests first.", "streamingBehavior": "steer" }),
        json!({ "type": "prompt", "message": "Then write it up.", "streamingBehavior": "followUp" }),
        json!({ "type": "clear_queue" }),
        json!({ "type": "abort" }),
    ];
    assert_eq!(recorder.commands(), sent);
}

#[gpui::test]
fn runs_are_stopped_and_their_prompts_recalled(cx: &mut TestAppContext) {
    let harness = Harness::start(&["abort"]);
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, harness.conversations[0].id());

    type_text(cx, "Go");
    click(cx, "send");
    run_until(&store, cx, is_running);
    click(cx, "stop");
    run_until(&store, cx, |store| !is_running(store));

    // Clicking a button leaves the focus in the input.
    type_text(cx, "Go again");
    press(cx, "enter");
    run_until(&store, cx, is_running);
    type_text(cx, "a draft");
    press(cx, "escape");
    run_until(&store, cx, |store| !is_running(store));
    assert_eq!(text(&store, cx), "a draft");

    press(cx, "secondary-a");
    press(cx, "backspace");
    let prompts = [
        "Run the bash command `sleep 30 && echo finished` and report the output.",
        "Write a 400-word story about a lighthouse keeper.",
    ];
    for prompt in prompts {
        press(cx, "up");
        assert_eq!(text(&store, cx), prompt);
    }
    // Newer from the end of the text.
    press(cx, "down");
    assert_eq!(text(&store, cx), prompts[1]);
    press(cx, "down");
    assert_eq!(text(&store, cx), prompts[0]);
    press(cx, "down");
    assert_eq!(text(&store, cx), "");
}

#[gpui::test]
fn images_are_pasted_dropped_and_picked(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/composer.jsonl"]);
    let recorder = Recorder::new(&harness);
    let conversation = &harness.conversations[0];
    let (store, cx) = open_window_on(recorder.api.clone(), cx);
    select(&store, cx, conversation.id());
    let file = Path::new(&conversation.cwd).join("shot.png");
    fs::write(&file, png()).unwrap();

    paste_image(cx);
    wait_for_attachments(&store, cx, 1);

    let position = point(px(700.), px(200.));
    let paths = ExternalPaths([file.clone()].into_iter().collect());
    cx.simulate_event(FileDropEvent::Entered { position, paths });
    cx.simulate_event(FileDropEvent::Submit { position });
    wait_for_attachments(&store, cx, 2);

    click(cx, "attach");
    cx.simulate_path_prompt_response(|_| Some(vec![file]));
    wait_for_attachments(&store, cx, 3);

    type_text(cx, "What is this?");
    press(cx, "enter");
    run_until(&store, cx, is_running);
    assert!(draft(&store, cx).attachments.is_empty());
    let image = json!({ "type": "image", "data": BASE64_STANDARD.encode(png()), "mimeType": "image/png" });
    let prompt = json!({ "type": "prompt", "message": "What is this?", "images": [image, image, image] });
    assert_eq!(recorder.commands(), [prompt]);
}

#[gpui::test]
fn a_failed_send_keeps_the_draft_and_shows_the_error(cx: &mut TestAppContext) {
    let mut harness = Harness::start(&["dev/commands.jsonl"]);
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, harness.conversations[0].id());
    paste_image(cx);
    wait_for_attachments(&store, cx, 1);
    type_text(cx, "What is this?");
    // pi refuses the prompt, which its recording doesn't have; then the server is gone.
    for errors in 1..=2 {
        press(cx, "enter");
        wait(cx, |cx| cx.update(|window, cx| window.notifications(cx).len()) == errors);
        assert_eq!(text(&store, cx), "What is this?");
        assert_eq!(draft(&store, cx).attachments.len(), 1);
        harness.stop();
    }
}

#[gpui::test]
fn each_conversation_has_its_draft(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/composer.jsonl", "short-answer"]);
    let [first, second] = [0, 1].map(|i| harness.conversations[i].id());
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, first);
    type_text(cx, "for the first");
    press(cx, "left");
    paste_image(cx);
    wait_for_attachments(&store, cx, 1);

    select(&store, cx, second);
    assert_eq!(text(&store, cx), "");
    type_text(cx, "for the second");

    // The caret is where it was.
    select(&store, cx, first);
    type_text(cx, "!");
    assert_eq!(text(&store, cx), "for the firs!t");
    assert_eq!(draft(&store, cx).attachments.len(), 1);
    select(&store, cx, second);
    assert_eq!(text(&store, cx), "for the second");
    assert!(draft(&store, cx).attachments.is_empty());
}

#[gpui::test]
fn commands_and_files_are_completed(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/composer.jsonl"]);
    let recorder = Recorder::new(&harness);
    let (store, cx) = open_window_on(recorder.api.clone(), cx);
    select(&store, cx, harness.conversations[0].id());

    type_text(cx, "/rev");
    wait(cx, |cx| shows(cx, "/skill:review"));
    press(cx, "enter");
    assert_eq!(text(&store, cx), "/skill:review ");
    assert!(!shows(cx, "/skill:review"));

    type_text(cx, "see @lib/util");
    wait(cx, |cx| shows(cx, "src/lib/util.ts"));
    press(cx, "tab");
    assert_eq!(text(&store, cx), "/skill:review see @src/lib/util.ts ");

    // Up from the first is the last. Escape closes the menu, and Enter then runs what was typed.
    press(cx, "secondary-a");
    type_text(cx, "/co");
    press(cx, "up");
    press(cx, "tab");
    assert_eq!(text(&store, cx), "");
    assert_eq!(cx.update(|window, cx| window.notifications(cx).len()), 1, "/scoped-models ran");
    type_text(cx, "/quit");
    assert!(shows(cx, "/quit"));
    press(cx, "escape");
    assert!(!shows(cx, "/quit"));
    press(cx, "enter");
    assert_eq!(text(&store, cx), "");
    assert_eq!(cx.update(|window, cx| window.notifications(cx).len()), 2, "/quit ran");
    assert!(recorder.commands().is_empty());
}

#[gpui::test]
fn a_bash_command_runs(cx: &mut TestAppContext) {
    let harness = Harness::start(&["bash-command"]);
    let recorder = Recorder::new(&harness);
    let (store, cx) = open_window_on(recorder.api.clone(), cx);
    select(&store, cx, harness.conversations[0].id());
    type_text(cx, "!!pwd");
    press(cx, "enter");
    wait(cx, |_| !recorder.commands().is_empty());
    let bash = json!({ "type": "bash", "command": "pwd", "excludeFromContext": true });
    assert_eq!(recorder.commands(), [bash]);
}

#[gpui::test]
fn an_extension_sets_the_text_once(cx: &mut TestAppContext) {
    let harness = Harness::start(&["extension-dialog", "short-answer"]);
    let [id, other] = [0, 1].map(|i| harness.conversations[i].id());
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, id);
    type_text(cx, "mine");
    send_prompt(&store, cx, id);
    wait(cx, |cx| draft(&store, cx).text == "s0 editor text");
    assert_eq!(text(&store, cx), "s0 editor text");
    press(cx, "secondary-a");
    type_text(cx, "mine again");
    // Its new snapshot still has the request.
    select(&store, cx, other);
    select(&store, cx, id);
    assert_eq!(text(&store, cx), "mine again");
}

#[gpui::test]
fn typing_does_not_render_the_transcript(cx: &mut TestAppContext) {
    let harness = Harness::start(&["history"]);
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, harness.conversations[0].id());
    cx.simulate_input("a");
    let before = RENDERS.get();
    cx.simulate_input("bcd");
    cx.simulate_keystrokes("left right backspace");
    assert_eq!(draft(&store, cx).text, "abc");
    assert_eq!(RENDERS.get(), before);
}

#[gpui::test]
fn a_starting_agent_takes_input_once_it_is_ready(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/composer.jsonl"]);
    let (store, cx) = open_window(&harness, cx);
    let agent = block_on(harness.api.open_agent(&harness.conversations[0].cwd)).unwrap();
    assert_eq!(agent.status, "starting");
    select(&store, cx, &agent.id);
    run_until(&store, cx, |store| store.open_agent().unwrap().status == "ready");
    type_text(cx, "hi");
    assert_eq!(text(&store, cx), "hi");
}
