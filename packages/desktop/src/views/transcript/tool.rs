//! A tool call: its line over its body, or the card its renderer draws instead.

use gpui_kit::component::v_flex;
use gpui_kit::*;
use pi_code_client::turns::Step;

use super::RowContext;
use crate::tools::{self, web_access::review_button};
use crate::views::look::LABEL_COLUMN;
use crate::views::tool_line::tool_line;

pub fn render(row: &RowContext, step: &Step, window: &mut Window, cx: &mut App) -> AnyElement {
    let conversation = row.store.read(cx).conversation.as_ref();
    let Some(call) = conversation.and_then(|conversation| conversation.call(step)) else {
        return div().into_any_element();
    };
    let renderer = tools::renderer(&call.name);
    if renderer.is_card(&call) {
        return renderer.body(&call, &row.body, window, cx);
    }
    if call.status.is_active() {
        row.ticks.set(true);
    }
    let line = row.line(tool_line(row.key.clone(), &call, &row.body, window, cx));
    let under = if row.is_open() && renderer.has_parts() {
        None
    } else if row.is_open() {
        Some(div().pb_2().child(renderer.body(&call, &row.body, window, cx)))
    } else {
        call.curator_url.as_ref().and_then(|url| review(row, url))
    };
    match under {
        Some(under) => v_flex().w_full().child(line).child(under).into_any_element(),
        None => line.into_any_element(),
    }
}

/// The button of a closed row whose call waits for the user.
pub fn review(row: &RowContext, url: &SharedString) -> Option<Div> {
    let button = review_button(row.body.id(url), url)?;
    Some(div().flex().py_1().pl(LABEL_COLUMN).child(button))
}
