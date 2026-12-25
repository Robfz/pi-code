//! What the bodies of several tools are made of, besides the step line, the card and Markdown.

use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::Body;
use crate::views::look::{Look, META, MICRO};
use crate::views::{StepLine, selectable};

/// Longest output shown, in bytes: what doesn't fit isn't laid out.
const MAX_OUTPUT: usize = 20_000;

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

/// Text as a terminal shows it. A long one scrolls inside, and an endless one is cut.
pub fn output_block(id: SharedString, text: &str, is_error: bool, cx: &App) -> impl IntoElement + use<> {
    let look = Look::of(cx);
    let text = text.trim_end_matches('\n');
    let text = if text.len() <= MAX_OUTPUT {
        SharedString::from(text.to_owned())
    } else {
        let end = text.floor_char_boundary(MAX_OUTPUT);
        format!("{}\n… {} more bytes", &text[..end], text.len() - end).into()
    };
    div()
        .id(id.clone())
        .max_h(px(320.))
        .overflow_y_scroll()
        .text_color(if is_error { look.error_text } else { look.subtle })
        .map(|block| look.mono(block))
        .child(selectable(&id, &text))
}

/// A word about the call: that there is no output, that it was cut.
pub fn note(text: impl Into<SharedString>, cx: &App) -> Div {
    div().text_size(MICRO).text_color(Look::of(cx).muted).child(text.into())
}
