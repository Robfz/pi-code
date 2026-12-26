//! What is in the place of the conversation that was on screen when its agent went (`Store::closed`).

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{HEADER_HEIGHT, ProjectPicker};
use crate::store::{Closed, Store};
use crate::visible::visible;

/// `Store::can_reopen` says whether to offer `Store::reopen`, and `Store::opening` whether that is on its way.
pub fn render(closed: &Closed, store: &Entity<Store>, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let state = store.read(cx);
    let opening = state.opening();
    let can_reopen = state.can_reopen();
    let reopen = can_reopen.then(|| {
        let store = store.clone();
        let is_reopening = opening.is_some_and(|opening| opening.key == closed.session_file);
        Button::new("reopen")
            .primary()
            .small()
            .icon(IconName::RotateCcw)
            .label("Reopen")
            .loading(is_reopening)
            .disabled(opening.is_some())
            .on_click(move |_, _, cx| store.update(cx, |store, cx| store.reopen(cx)))
    });
    let start = ProjectPicker::button("start-conversation", store.clone());
    let title = div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD);
    v_flex()
        .size_full()
        .child(
            h_flex()
                .flex_none()
                .w_full()
                .h(HEADER_HEIGHT)
                .px_6()
                .gap_4()
                .border_b_1()
                .border_color(theme.border)
                .child(title.child(visible(closed.title.clone())))
                .child(
                    div()
                        .flex_none()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child("Conversation closed"),
                ),
        )
        .child(
            v_flex()
                .id("closed")
                .role(Role::Group)
                .aria_label("Conversation closed")
                .test_support()
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .gap_2()
                .px_6()
                .text_center()
                .child(Icon::new(IconName::MessageSquareOff).size_8().text_color(theme.muted_foreground))
                .child(div().font_weight(FontWeight::MEDIUM).child("This conversation is no longer running"))
                .child(
                    div()
                        .max_w(px(400.))
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child("It was stopped elsewhere, closed after being idle, or its worktree was removed."),
                )
                .child(
                    h_flex()
                        .pt_2()
                        .gap_2()
                        .children(reopen)
                        .child(start.when(!can_reopen, |button| button.primary())),
                ),
        )
        .into_any_element()
}
