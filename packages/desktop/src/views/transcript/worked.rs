//! The work of a finished turn, folded: "Worked for 2m 14s".

use gpui_kit::assets::IconName;
use gpui_kit::*;

use super::RowContext;
use crate::format;
use crate::views::StepLine;

pub fn render(row: &RowContext, duration_ms: Option<f64>, _: &App) -> AnyElement {
    let label = duration_ms.map_or("Worked".into(), |ms| format!("Worked for {}", format::seconds(ms)));
    let label = SharedString::from(label);
    let line = StepLine::new(row.key.clone(), label.clone())
        .icon(IconName::ListChecks)
        .child(div().font_weight(FontWeight::MEDIUM).child(label));
    row.line(line).into_any_element()
}
