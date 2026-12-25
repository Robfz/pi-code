//! A part of a call's body, whose card spans the rows of all of them.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::RowContext;
use crate::tools::PartView;
use crate::views::body_card;

pub fn render(
    row: &RowContext,
    part: &dyn PartView,
    is_first: bool,
    is_last: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    if part.ticks() {
        row.ticks.set(true);
    }
    let content = part.render(&row.body, window, cx);
    let card = body_card(cx)
        .when(!is_first, |card| card.rounded_t(px(0.)).pt_0())
        .when(!is_last, |card| card.rounded_b(px(0.)).pb_0())
        .child(content);
    div().when(is_last, |row| row.pb_2()).child(card).into_any_element()
}
