//! What the Changes tab compares, at its top: Uncommitted or Branch, and for a branch its base, whether
//! what isn't committed counts, and a fetch. It wraps in a narrow pane.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _, Toggle, ToggleGroup};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Changes, State};
use crate::views::error_text;
use crate::views::look::{Look, MICRO, MICRO_LINE};
use crate::views::review::file_row::totals;

const MODES: [&str; 2] = ["Uncommitted", "Branch"];

impl Changes {
    pub(super) fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_branch = self.mode(cx).branch;
        let stack = self.stack.read(cx);
        let has_files = matches!(self.state, State::Loaded(_)) && stack.len() > 0;
        let totals = has_files.then(|| totals(stack.len(), stack.counts(), &Look::of(cx)).ml_auto());
        h_flex()
            .w_full()
            .flex_wrap()
            .gap_x_3()
            .gap_y_2()
            .px_3()
            .py_2()
            .child(self.render_modes(is_branch, cx))
            .when(is_branch, |bar| {
                bar.child(self.render_picker(cx))
                    .child(self.render_uncommitted(cx))
                    .child(self.render_fetch(cx))
            })
            .children(totals)
    }

    /// One of them is always on.
    fn render_modes(&self, is_branch: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = Look::of(cx);
        let toggle = |(ix, name): (usize, &'static str)| {
            let is_on = (ix == 1) == is_branch;
            Toggle::new(name)
                .label(name)
                .checked(is_on)
                .h(px(24.))
                .px_2p5()
                .text_size(MICRO)
                .text_color(if is_on { look.foreground } else { look.muted })
                .when(is_on, |toggle| toggle.bg(look.raised).shadow_xs())
        };
        ToggleGroup::new("diff-mode")
            .single()
            .small()
            .accessibility_label("Diff mode")
            .flex_none()
            .gap_0p5()
            .p_0p5()
            .rounded(cx.theme().radius)
            .bg(look.chip)
            .children(MODES.into_iter().enumerate().map(toggle))
            // None is checked after a click on the one that is on.
            .on_click(cx.listener(|this, checked: &Vec<bool>, _, cx| {
                if let Some(ix) = checked.iter().position(|checked| *checked) {
                    this.set_mode(|mode| mode.branch = ix == 1, cx);
                }
            }))
    }

    fn render_uncommitted(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = Look::of(cx);
        Switch::new("include-uncommitted")
            .small()
            .label("Include uncommitted")
            .checked(self.mode(cx).uncommitted)
            .flex_none()
            .text_size(MICRO)
            .line_height(MICRO_LINE)
            .text_color(look.muted)
            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                this.set_mode(|mode| mode.uncommitted = *checked, cx);
            }))
    }

    fn render_fetch(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_fetching = self.fetch.is_some();
        Button::new("fetch-origin")
            .ghost()
            .small()
            .flex_none()
            .icon(IconName::RefreshCw)
            .label("Fetch")
            .text_size(MICRO)
            .text_color(Look::of(cx).muted)
            .loading(is_fetching)
            .disabled(is_fetching)
            .on_click(cx.listener(|this, _, window, cx| this.fetch(window, cx)))
    }
}

pub fn fetch_error(error: SharedString, cx: &App) -> impl IntoElement + use<> {
    let line = div().w_full().px_3().py_1p5().border_b_1().border_color(Look::of(cx).hairline);
    line.text_size(MICRO).line_height(MICRO_LINE).child(error_text(error, cx))
}
