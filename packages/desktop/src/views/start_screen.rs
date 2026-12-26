//! What is in the place of a conversation when none is open.

use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::*;

use super::ProjectPicker;
use crate::store::Store;

pub fn render(store: &Entity<Store>, cx: &App) -> AnyElement {
    v_flex()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_4()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child("Pick a conversation or start a new one")
        .child(ProjectPicker::button("start-conversation", store.clone()))
        .into_any_element()
}
