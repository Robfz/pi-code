//! Why an answer, or a run, ended before it was done.

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::*;
use pi_code_client::turns::Stop;

use super::RowContext;
use crate::views::look::{ICON, INSET, LEAD_GAP, Look, META, SMALL_ICON, STEP, STEP_LINE};
use crate::views::selectable;

pub fn render(row: &RowContext, stop: &Stop, cx: &App) -> AnyElement {
    let look = Look::of(cx);
    let note = h_flex().gap_2().text_size(META).text_color(look.muted);
    match stop {
        Stop::Error(error) => self::error(row, &error.clone().into(), cx),
        Stop::Aborted => {
            note.child(Icon::new(IconName::Square).size(SMALL_ICON)).child("Stopped").into_any_element()
        }
        Stop::Truncated => note.child("Output truncated (token limit)").into_any_element(),
    }
}

pub fn error(row: &RowContext, error: &SharedString, cx: &App) -> AnyElement {
    let look = Look::of(cx);
    div()
        .id(row.key.clone())
        .role(Role::Alert)
        .aria_label(error.clone())
        .test_support()
        .flex()
        .items_start()
        .gap(LEAD_GAP)
        .rounded(px(12.))
        .bg(look.error_soft)
        .px(INSET)
        .py_3()
        .text_size(STEP)
        .line_height(STEP_LINE)
        .text_color(look.error_text)
        .child(Icon::new(IconName::CircleAlert).size(ICON).flex_none().mt_0p5())
        .child(selectable(&row.body.id("text"), error).flex_1().min_w_0())
        .into_any_element()
}
