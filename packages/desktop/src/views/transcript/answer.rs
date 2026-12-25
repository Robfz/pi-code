//! Text of the assistant, as Markdown.

use std::sync::Arc;

use gpui_kit::*;

use super::RowContext;
use crate::views::look::{BODY, BODY_LINE};
use crate::views::markdown::{References, markdown};

pub fn render(row: &RowContext, text: &Arc<str>, cx: &App) -> AnyElement {
    let references = References::of_answers(row.store.read(cx));
    let text = markdown(row.key.clone(), text.clone().into(), &row.store, cx).references(references);
    div().text_size(BODY).line_height(BODY_LINE).child(text).into_any_element()
}
