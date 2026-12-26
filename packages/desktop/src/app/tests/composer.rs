//! The composer, typed into and clicked in the headless window, against a real server with fake pi.

use std::fs;
use std::io::Cursor;
use std::path::Path;

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use futures_lite::future::block_on;
use gpui_kit::component::WindowExt as _;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    ClipboardItem, Entity, ExternalPaths, FileDropEvent, Image, ImageFormat, TestAppContext,
    VisualTestContext, point, px, size,
};
use image::{DynamicImage, RgbImage};
use serde_json::json;

use super::harness::Harness;
use super::proxy::Proxy;
use super::recording::Recording;
use super::{
    is_running, open_window, open_window_on, press, run_until, select, send_prompt, shows, type_text, wait,
};
use crate::commands::{self, Command};
use crate::drafts::Draft;
use crate::review::{ReviewState, Tab};
use crate::store::Store;
use crate::views::renders::TRANSCRIPT;

fn click(cx: &mut VisualTestContext, id: &'static str) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    });
    cx.run_until_parked();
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

/// An image of one colour.
pub fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    let image = DynamicImage::from(RgbImage::from_pixel(width, height, image::Rgb([200, 30, 30])));
    image.write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
    bytes
}

fn paste_image(cx: &mut VisualTestContext) {
    let image = Image::from_bytes(ImageFormat::Png, png(8, 4));
    cx.write_to_clipboard(ClipboardItem::new_image(&image));
    press(cx, "secondary-v");
}

#[gpui::test]
fn a_run_is_steered_queued_on_and_taken_back(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/composer.jsonl"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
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
    assert_eq!(proxy.commands(), sent);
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
    let proxy = Proxy::new(&harness);
    let conversation = &harness.conversations[0];
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    select(&store, cx, conversation.id());
    let file = Path::new(&conversation.cwd).join("shot.png");
    fs::write(&file, png(8, 4)).unwrap();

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
    let image =
        json!({ "type": "image", "data": BASE64_STANDARD.encode(png(8, 4)), "mimeType": "image/png" });
    let prompt = json!({ "type": "prompt", "message": "What is this?", "images": [image, image, image] });
    assert_eq!(proxy.commands(), [prompt]);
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
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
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
    assert!(proxy.commands().is_empty());
}

#[gpui::test]
fn a_bash_command_runs(cx: &mut TestAppContext) {
    let harness = Harness::start(&["bash-command"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    select(&store, cx, harness.conversations[0].id());
    type_text(cx, "!!pwd");
    press(cx, "enter");
    wait(cx, |_| !proxy.commands().is_empty());
    let bash = json!({ "type": "bash", "command": "pwd", "excludeFromContext": true });
    assert_eq!(proxy.commands(), [bash]);
}

#[gpui::test]
fn typing_does_not_render_the_transcript(cx: &mut TestAppContext) {
    let harness = Harness::start(&["history"]);
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, harness.conversations[0].id());
    // The server can have something to say meanwhile.
    wait(cx, |cx| {
        let before = TRANSCRIPT.get();
        let text = draft(&store, cx).text;
        cx.simulate_input("bcd");
        cx.simulate_keystrokes("left right backspace");
        assert_eq!(draft(&store, cx).text, text + "bc");
        TRANSCRIPT.get() == before
    });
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

#[gpui::test]
fn a_failed_send_goes_ahead_of_the_next_message_without_the_focus(cx: &mut TestAppContext) {
    let mut harness = Harness::start(&["dev/composer.jsonl"]);
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, harness.conversations[0].id());
    harness.stop();
    paste_image(cx);
    wait_for_attachments(&store, cx, 1);
    // The answers are only seen once the app runs on.
    cx.update(|window, cx| window.input("one", cx));
    cx.update(|window, cx| window.press("enter", cx));
    cx.update(|window, cx| window.input("two", cx));
    cx.update(|window, cx| window.press("enter", cx));
    cx.update(|window, cx| window.input("three", cx));
    cx.update(|window, cx| commands::run(Command::NewConversation, window, cx));
    wait(cx, |cx| cx.update(|window, cx| window.notifications(cx).len()) == 2);
    type_text(cx, "found");
    assert_eq!(text(&store, cx), "one\n\ntwo\n\nthree");
    assert_eq!(draft(&store, cx).attachments.len(), 1);
}

#[gpui::test]
fn a_command_from_the_menu_leaves_the_attachments(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/composer.jsonl"]);
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, harness.conversations[0].id());
    paste_image(cx);
    wait_for_attachments(&store, cx, 1);
    type_text(cx, "/quit");
    press(cx, "enter");
    assert_eq!(cx.update(|window, cx| window.notifications(cx).len()), 1, "/quit ran");
    assert_eq!(text(&store, cx), "");
    assert_eq!(draft(&store, cx).attachments.len(), 1);
}

#[gpui::test]
fn names_of_files_and_branches_show_what_does_not(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review"]);
    let conversation = &harness.conversations[0];
    let (folder, name) = ("od\u{202e}d", "sli\u{200b}ces.ts");
    fs::create_dir(format!("{}/{folder}", conversation.cwd)).unwrap();
    fs::write(format!("{}/{folder}/{name}", conversation.cwd), "").unwrap();
    conversation.git(&["checkout", "--quiet", "-b", "ma\u{202e}in"]);
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, conversation.id());
    send_prompt(&store, cx, conversation.id());
    wait(cx, |cx| shows(cx, "Branch ma\\u{202e}in"));
    type_text(cx, "@ces.ts");
    wait(cx, |cx| shows(cx, "od\\u{202e}d/sli\\u{200b}ces.ts"));
    press(cx, "enter");
    assert_eq!(text(&store, cx), format!("@{folder}/{name} "));
}

#[gpui::test]
fn files_go_where_they_were_picked_for(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/composer.jsonl", "short-answer"]);
    let [first, second] = [0, 1].map(|i| harness.conversations[i].id());
    let file = Path::new(&harness.conversations[0].cwd).join("notes.txt");
    fs::write(&file, "note").unwrap();
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, first);
    click(cx, "attach");
    select(&store, cx, second);
    cx.simulate_path_prompt_response(|_| Some(vec![file]));
    let attached = |cx: &mut VisualTestContext, agent: &str| {
        store.read_with(cx, |store, cx| store.drafts.read(cx).get(agent).map_or(0, |d| d.attachments.len()))
    };
    wait(cx, |cx| attached(cx, first) + attached(cx, second) == 1);
    assert_eq!((attached(cx, first), attached(cx, second)), (1, 0));
}

#[gpui::test]
fn a_message_waits_for_its_images(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/composer.jsonl"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    select(&store, cx, harness.conversations[0].id());
    type_text(cx, "What is this?");
    let image = Image::from_bytes(ImageFormat::Png, png(8, 4));
    cx.write_to_clipboard(ClipboardItem::new_image(&image));
    // Enter comes while the image is being read.
    cx.update(|window, cx| window.press("secondary-v", cx));
    cx.update(|window, cx| window.press("enter", cx));
    wait_for_attachments(&store, cx, 1);
    assert_eq!(text(&store, cx), "What is this?");
    assert!(proxy.commands().is_empty());
    press(cx, "enter");
    wait(cx, |_| !proxy.commands().is_empty());
    assert_eq!(proxy.commands()[0]["images"].as_array().unwrap().len(), 1);
}

#[gpui::test]
fn the_highlighted_command_stays_when_pi_commands_arrive(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/composer.jsonl"]);
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, harness.conversations[0].id());
    // The last of the client's own, before pi's `commit` goes ahead of it.
    cx.update(|window, cx| window.input("/co", cx));
    cx.update(|window, cx| window.press("up", cx));
    wait(cx, |cx| shows(cx, "/commit"));
    press(cx, "enter");
    assert_eq!(text(&store, cx), "");
    assert_eq!(cx.update(|window, cx| window.notifications(cx).len()), 1, "/scoped-models ran");
}

#[gpui::test]
fn enter_sends_what_is_typed_past_the_files_found(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/composer.jsonl"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    select(&store, cx, harness.conversations[0].id());
    type_text(cx, "see @lib/util");
    wait(cx, |cx| shows(cx, "src/lib/util.ts"));
    cx.update(|window, cx| window.input("s", cx));
    cx.update(|window, cx| window.press("tab", cx));
    cx.update(|window, cx| window.press("enter", cx));
    wait(cx, |_| !proxy.commands().is_empty());
    assert_eq!(proxy.commands()[0]["message"], "see @lib/utils");
}

#[gpui::test]
fn references_are_units_wherever_the_text_comes_from(cx: &mut TestAppContext) {
    let said = ["#12 is odd", "@src/app.ts:3 too"].map(|text| ("user", text.to_owned()));
    let recording = Recording::session(&said);
    let harness = Harness::start(&[recording.path(), "history"]);
    let [first, second] = [0, 1].map(|i| harness.conversations[i].id());
    let (store, cx) = open_window(&harness, cx);
    select(&store, cx, first);
    // Recalled, with the caret at the start.
    press(cx, "up");
    assert_eq!(text(&store, cx), "@src/app.ts:3 too");
    press(cx, "up");
    press(cx, "delete");
    assert_eq!(text(&store, cx), " is odd");
    press(cx, "secondary-a");
    type_text(cx, "see @src/app.ts:3");
    // Left and opened again.
    select(&store, cx, second);
    select(&store, cx, first);
    assert_eq!(text(&store, cx), "see @src/app.ts:3");
    press(cx, "backspace");
    assert_eq!(text(&store, cx), "see ");
    // Set by an extension, another client or Stop & edit.
    store.update(cx, |store, cx| {
        store.drafts.update(cx, |drafts, cx| drafts.replace(first, "Fix\n#7".into(), cx));
    });
    cx.run_until_parked();
    press(cx, "backspace");
    assert_eq!(text(&store, cx), "Fix\n");
}

/// The review of the open conversation.
fn review(store: &Entity<Store>, cx: &mut VisualTestContext) -> ReviewState {
    store.read_with(cx, |store, cx| {
        store.review.read(cx).of(&store.conversation.as_ref().unwrap().agent_id).clone()
    })
}

/// The tab of the pane, or None while that is closed.
fn tab(store: &Entity<Store>, cx: &mut VisualTestContext) -> Option<Tab> {
    Some(review(store, cx)).filter(|review| review.pane_open).map(|review| review.tab)
}

fn prs(store: &Store) -> Vec<u32> {
    store.open_prs().iter().map(|pr| pr.number).collect()
}

#[gpui::test]
fn the_pull_requests_that_a_message_names_open_once_it_is_sent(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review:dev/composer.jsonl"]);
    let proxy = Proxy::new(&harness);
    let conversation = &harness.conversations[0];
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    select(&store, cx, conversation.id());
    // Commands of the client's own name none, and a file is what someone else wrote.
    type_text(cx, "/quit #9");
    press(cx, "enter");
    assert_eq!((text(&store, cx), tab(&store, cx)), (String::new(), None));
    let file = Path::new(&conversation.cwd).join("notes.txt");
    fs::write(&file, "As #9 says").unwrap();
    click(cx, "attach");
    cx.simulate_path_prompt_response(|_| Some(vec![file]));
    wait_for_attachments(&store, cx, 1);

    proxy.hold(Some("\"type\":\"prompt\""));
    type_text(cx, "Is #8 like #7");
    press(cx, "enter");
    wait(cx, |_| !proxy.commands().is_empty());
    assert_eq!((review(&store, cx).opening, tab(&store, cx)), (vec![], None), "it isn't sent yet");
    proxy.hold(Some("\"number\""));
    wait(cx, |cx| tab(&store, cx) == Some(Tab::Pr(7)));
    assert_eq!(review(&store, cx).opening, [8, 7]);
    assert!(proxy.commands()[0]["message"].as_str().unwrap().ends_with("Is #8 like #7"));
    // The focus stays where it was.
    type_text(cx, "And #8?");
    assert_eq!(text(&store, cx), "And #8?");
    proxy.hold(None);
    run_until(&store, cx, |store| prs(store) == [8, 7]);

    // What steers the run is a message too, and what is queued.
    run_until(&store, cx, is_running);
    press(cx, "enter");
    wait(cx, |cx| tab(&store, cx) == Some(Tab::Pr(8)));
    type_text(cx, "Then #7");
    press(cx, "alt-enter");
    wait(cx, |cx| tab(&store, cx) == Some(Tab::Pr(7)));
}

#[gpui::test]
fn what_is_no_message_or_is_not_sent_opens_nothing(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review:dev/commands.jsonl", "bash-command"]);
    let (store, cx) = open_window(&harness, cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    select(&store, cx, harness.conversations[0].id());
    // pi refuses the prompt, which its recording doesn't have.
    type_text(cx, "See #7");
    press(cx, "enter");
    wait(cx, |cx| cx.update(|window, cx| window.notifications(cx).len()) == 1);
    assert_eq!(text(&store, cx), "See #7");
    assert_eq!(review(&store, cx), ReviewState::default());
    // A command for the shell is none.
    select(&store, cx, harness.conversations[1].id());
    let entries = |store: &Store| store.session().unwrap().transcript.entries.len();
    let before = store.read_with(cx, |store, _| entries(store));
    type_text(cx, "!echo #7");
    press(cx, "enter");
    run_until(&store, cx, |store| entries(store) > before);
    assert_eq!((text(&store, cx), review(&store, cx)), (String::new(), ReviewState::default()));
}

#[gpui::test]
fn in_a_narrow_window_a_sent_message_leaves_the_conversation_in_sight(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review:dev/composer.jsonl"]);
    let (store, cx) = open_window(&harness, cx);
    cx.simulate_resize(size(px(900.), px(700.)));
    select(&store, cx, harness.conversations[0].id());
    type_text(cx, "See #7");
    press(cx, "enter");
    run_until(&store, cx, |store| prs(store) == [7]);
    assert_eq!(tab(&store, cx), None);
    type_text(cx, "typed");
    assert_eq!(text(&store, cx), "typed");
    // The pane opens on it.
    assert_eq!(review(&store, cx).tab, Tab::Pr(7));
}

#[gpui::test]
fn a_pane_opened_while_a_message_is_sent_stays_open_in_a_narrow_window(cx: &mut TestAppContext) {
    let harness = Harness::start(&["review:dev/composer.jsonl"]);
    let proxy = Proxy::new(&harness);
    let (store, cx) = open_window_on(proxy.api.clone(), cx);
    cx.simulate_resize(size(px(900.), px(700.)));
    select(&store, cx, harness.conversations[0].id());
    proxy.hold(Some("\"type\":\"prompt\""));
    type_text(cx, "See #7");
    press(cx, "enter");
    store.update(cx, |store, cx| store.open_changes(cx));
    proxy.hold(None);
    run_until(&store, cx, |store| prs(store) == [7]);
    wait(cx, |cx| review(&store, cx).opening.is_empty());
    assert_eq!(tab(&store, cx), Some(Tab::Changes));
}
