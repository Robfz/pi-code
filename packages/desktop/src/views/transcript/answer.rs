//! Text of the assistant, as Markdown.

use std::sync::Arc;

use gpui_kit::*;

use super::RowContext;
use crate::views::look::{BODY, BODY_LINE};
use crate::views::markdown::markdown;

pub fn render(row: &RowContext, text: &Arc<str>, cx: &App) -> AnyElement {
    let text = markdown(row.key.clone(), text.clone().into(), &row.store, cx);
    div().text_size(BODY).line_height(BODY_LINE).child(text).into_any_element()
}
