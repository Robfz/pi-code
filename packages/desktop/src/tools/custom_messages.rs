//! The messages extensions add to the transcript, by their type.

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::*;
use pi_code_client::protocol::CustomMessage;

use super::{Body, NamedText};
use crate::views::body_card;
use crate::views::look::{Look, MICRO, SMALL_ICON};

const CONTENT: &str = "content";

/// The Markdown `card` shows, as `ToolRenderer::markdown` names it.
pub fn markdown(message: &CustomMessage, _: &Body, _: &App) -> Vec<NamedText> {
    vec![(CONTENT.into(), message.content.text().into())]
}

pub fn card(message: &CustomMessage, body: &Body, _: &mut Window, cx: &mut App) -> AnyElement {
    let look = Look::of(cx);
    let kind = h_flex()
        .mb_1()
        .gap_1p5()
        .text_size(MICRO)
        .text_color(look.muted)
        .child(Icon::new(IconName::Puzzle).size(SMALL_ICON))
        .child(look.mono(div()).text_size(MICRO).child(SharedString::from(message.custom_type.clone())));
    let content = body.markdown(CONTENT, message.content.text().into(), cx);
    body_card(cx).rounded(px(12.)).child(kind).child(content).into_any_element()
}
