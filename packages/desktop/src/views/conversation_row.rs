//! What every list of conversations shows of one: the mark of its status and the line under its title.

use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::overview::{Meta, Status};

use super::look::Look;
use super::text_tone;
use crate::visible::visible;

/// The web's status mark: a green check for Finished, a halo around the dots that call for a look,
/// a hollow ring at rest.
pub fn status_mark(status: Status, cx: &App) -> Div {
    let (theme, look) = (cx.theme(), Look::of(cx));
    let dot = |color: Hsla| div().size_2().rounded_full().bg(color);
    let halo = |color: Hsla| div().p(px(3.)).rounded_full().bg(color.opacity(0.25)).child(dot(color));
    let mark = match status {
        Status::Input => halo(theme.warning),
        Status::Working => halo(look.accent),
        Status::Failed => dot(theme.danger),
        Status::Finished => div().child(Icon::new(IconName::Check).xsmall().text_color(theme.success)),
        Status::Closed | Status::Idle => {
            div().size_2().rounded_full().border(px(1.5)).border_color(look.faint)
        }
    };
    h_flex().size_4().flex_none().justify_center().child(mark)
}

/// The line under the title of a conversation with this status, which gives way at its end.
pub fn meta_line(meta: Meta, status: Status, cx: &App) -> Div {
    let theme = cx.theme();
    let color = text_tone(if status == Status::Input { theme.warning } else { theme.danger }, cx);
    let has_both = meta.lead.is_some() && !meta.rest.is_empty();
    h_flex()
        .min_w_0()
        .children(meta.lead.map(|lead| div().flex_none().text_color(color).child(lead)))
        .when(has_both, |line| line.child(div().flex_none().child(" · ")))
        .child(div().min_w_0().truncate().child(visible(meta.rest)))
}
