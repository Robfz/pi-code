//! Images in messages and tool results: decoded while they are in sight.

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use gpui_kit::px;
use serde_json::{Value, json};

use super::composer::png;
use super::recording::Recording;
use super::transcript::{draw, jump};
use super::*;
use crate::views::renders::IMAGES;

#[gpui::test]
fn images_are_decoded_only_while_they_are_in_sight(cx: &mut TestAppContext) {
    let image = |width, height| json!({ "type": "image", "mimeType": "image/png", "data": BASE64_STANDARD.encode(png(width, height)) });
    let text = |text: &str| json!({ "type": "text", "text": text });
    let broken = json!({ "type": "image", "mimeType": "image/png", "data": "AQID" });
    let call = json!({ "type": "toolCall", "id": "r", "name": "read", "arguments": { "path": "a.png" } });
    let answer = |content: Value| json!({ "role": "assistant", "content": content, "stopReason": "stop" });
    let messages = [
        json!({ "role": "user", "content": [text("Look"), image(1600, 1024), broken] }),
        answer(json!([call])),
        json!({ "role": "toolResult", "toolCallId": "r", "toolName": "read", "content": [image(64, 32)] }),
        answer(json!([text(&"A line of the answer.\n\n".repeat(200))])),
        json!({ "role": "user", "content": "Thanks" }),
    ];
    let recording = Recording::messages(&messages);
    let harness = Harness::start(&[recording.path(), "history"]);
    let (store, cx) = open_window(&harness, cx);
    let [id, other] = [0, 1].map(|ix| harness.conversations[ix].id());
    select(&store, cx, id);
    jump(&store, cx, 4);
    assert_eq!(IMAGES.get(), 0, "out of sight");

    jump(&store, cx, 0);
    assert_eq!(IMAGES.get(), 1);
    assert!(shows(cx, "Image 1"));
    let height = |cx: &mut VisualTestContext, ix: usize| {
        store.read_with(cx, |store, _| {
            let list = &store.conversation.as_ref().unwrap().list;
            list.bounds_for_item(ix).unwrap().size.height
        })
    };
    // 80px of the image, the line under it and what is around them.
    assert!((px(130.)..px(190.)).contains(&height(cx, 0)), "{}", height(cx, 0));

    // The row of the call, in the work of the turn.
    for ix in [1, 2] {
        store.update(cx, |store, cx| {
            let key = store.conversation.as_ref().unwrap().row(ix).unwrap().key.clone();
            store.set_open(&key, key.clone(), true, cx);
        });
        draw(cx);
        cx.run_until_parked();
    }
    draw(cx);
    assert_eq!(IMAGES.get(), 2);
    assert!((px(60.)..px(140.)).contains(&height(cx, 2)), "{}", height(cx, 2));

    // Out of sight in the same conversation, then in another.
    jump(&store, cx, 5);
    draw(cx);
    cx.run_until_parked();
    assert_eq!(IMAGES.get(), 0);
    jump(&store, cx, 0);
    assert_eq!(IMAGES.get(), 2);
    select(&store, cx, other);
    cx.run_until_parked();
    assert_eq!(IMAGES.get(), 0);
}
