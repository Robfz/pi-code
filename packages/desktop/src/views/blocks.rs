//! What is under the transcript's step lines and between them: cards and texts.

use gpui_kit::base::SelectableText;
use gpui_kit::*;

use super::look::{INSET, Look, STEP, STEP_LINE};

/// The card of a body under a step line.
pub fn body_card(cx: &App) -> Div {
    div()
        .w_full()
        .overflow_hidden()
        .rounded(px(16.))
        .bg(Look::of(cx).fill)
        .px(INSET)
        .py_3()
        .text_size(STEP)
        .line_height(STEP_LINE)
}

/// Plain text that is selected and copied as it is, along with the texts of the rows around it.
pub fn selectable(id: &SharedString, text: &SharedString) -> Div {
    div().cursor_text().child(SelectableText::new(id.clone(), text.clone()).in_paint_order())
}
