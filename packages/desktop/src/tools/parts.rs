//! What the bodies of several tools are made of, besides the step line, the card and Markdown.

use std::borrow::Cow;

use gpui_kit::component::v_flex;
use gpui_kit::*;

use super::{Body, ToolCall};
use crate::ansi::{plain_text, terminal_text};
use crate::views::lines::Lines;
use crate::views::look::{Look, META, MICRO};
use crate::views::{ScrollBox, StepLine};

/// The tallest that output is.
const MAX_OUTPUT: Pixels = px(320.);
/// A longer Markdown, in bytes, fills any box it is shown in, even when much of it are URLs, which don't
/// show. Only the part in sight is laid out.
const FILLS_BOX: usize = 8 * 1024;

/// The largest an image in a body is.
pub const MAX_IMAGE: Size<Pixels> = size(px(656.), px(256.));

/// A part of a body that opens under its title.
pub fn section<E: IntoElement>(
    body: &Body,
    name: &str,
    title: &'static str,
    open_by_default: bool,
    cx: &mut App,
    content: impl FnOnce(&mut App) -> E,
) -> Div {
    let is_open = body.is_open(name, open_by_default, cx);
    let look = Look::of(cx);
    let line = StepLine::new(body.id(name), title)
        .nested()
        .child(div().text_size(META).text_color(look.muted).child(title))
        .toggle(is_open, body.set_open(name, !is_open));
    v_flex().child(line).children(is_open.then(|| div().pt_1().child(content(cx))))
}

/// Output in a box of its own that scrolls once it is long. `read` makes what is shown of it:
/// `terminal_text` for a command's, else `plain_text`. Its end stays in sight while it `grows`. `name` is
/// unique in the body. None without any.
pub fn output(
    body: &Body,
    name: &str,
    text: &str,
    read: fn(&str) -> Cow<str>,
    grows: bool,
    is_error: bool,
    cx: &mut App,
) -> Option<AnyElement> {
    let lines = body
        .keep_grown(&format!("{name}-lines"), cx, |before, _| Lines::grown(before, read(text).into_owned()));
    if lines.text().is_empty() {
        return None;
    }
    let look = Look::of(cx);
    let output = lines.view(body.id(name), None);
    let output = ScrollBox::new(body.id(&format!("{name}-box")), MAX_OUTPUT, output).follow_end(grows);
    let color = if is_error { look.error_text } else { look.subtle };
    Some(look.mono(div()).text_color(color).child(output).into_any_element())
}

/// The error of a failed call.
pub fn failure(call: &ToolCall, body: &Body, cx: &mut App) -> AnyElement {
    let text = call.result.as_ref().map(|result| result.text()).unwrap_or_default();
    let read = if &*call.name == "bash" { terminal_text } else { plain_text };
    output(body, "error", &text, read, false, true, cx).unwrap_or_else(|| {
        let color = Look::of(cx).error_text;
        div().text_size(META).text_color(color).child("Failed (no output)").into_any_element()
    })
}

/// The Markdown `name` of the body, no higher than `max_height`: it scrolls inside.
pub fn markdown_box(name: &str, text: SharedString, max_height: Pixels, body: &Body, cx: &App) -> ScrollBox {
    let is_long = text.len() > FILLS_BOX;
    let id = body.id(&format!("{name}-box"));
    let view = body.markdown(name, text, cx);
    match view.list(cx).filter(|_| is_long) {
        Some(list) => {
            ScrollBox::of_list(id, max_height, list, view.scrollable(true), body.scroll_transcript())
        }
        None => ScrollBox::new(id, max_height, view),
    }
}

/// A word about the call: that there is no output, that it was cut.
pub fn note(text: impl Into<SharedString>, cx: &App) -> Div {
    div().text_size(MICRO).text_color(Look::of(cx).muted).child(text.into())
}
