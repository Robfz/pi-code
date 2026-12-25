//! The line under a finished turn: how long it took, what it cost, and a button to copy the answer.

use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::h_flex;
use gpui_kit::*;
use pi_code_client::turns::TurnStats;

use super::RowContext;
use crate::format;
use crate::views::look::{Look, META};

pub fn render(row: &RowContext, stats: &TurnStats, shows_duration: bool, cx: &App) -> AnyElement {
    let look = Look::of(cx);
    let duration = stats.duration_ms.filter(|_| shows_duration).map(format::seconds);
    let copy = stats.final_text.clone().map(|text| {
        Clipboard::new(row.key.clone()).label("Copy").accessibility_label("Copy response").value(text)
    });
    h_flex()
        .h_8()
        .gap_2()
        .text_size(META)
        .text_color(look.faint)
        .children(duration.into_iter().flat_map(|duration| [duration, "·".into()]))
        .child(format::cost(stats.cost))
        // The kit's button has the foreground's colour.
        .children(copy.map(|copy| div().opacity(0.7).child(copy)))
        .into_any_element()
}
