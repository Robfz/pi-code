//! The sidebar while it is closed: the running conversations by their numbers, which ⌘1–9 go to.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Placement, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::overview::{Listed, Status};

use super::Colors;
use crate::store::Store;
use crate::views::conversation_row::status_mark;
use crate::views::look::{META, MICRO_LINE};
use crate::visible::visible;

/// The longest title in a tooltip, in characters: the kit's doesn't wrap.
const LONGEST: usize = 80;

/// The numbered conversations, which scroll when there are many.
pub fn conversations(
    running: &[Listed],
    current: Option<&str>,
    scroll: &ScrollHandle,
    store: &Entity<Store>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let mut list = v_flex()
        .id("running")
        .role(Role::List)
        .aria_label("Active conversations")
        .test_support()
        .track_scroll(scroll)
        .overflow_y_scroll()
        .flex_1()
        .min_h_0()
        .w_full()
        .items_center()
        .gap_1()
        .py_2();
    for (ix, listed) in running.iter().enumerate() {
        let id = SharedString::from(format!("go-to:{}", listed.row.key));
        let focus = window.use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        if focus.is_focused(window) && window.last_input_was_keyboard() {
            scroll.scroll_to_item(ix);
        }
        let is_current = current == Some(&*listed.row.key);
        list = list.child(conversation(id, ix + 1, listed, is_current, store, cx).track_focus(&focus));
    }
    list
}

fn conversation(
    id: SharedString,
    position: usize,
    Listed { row, folder }: &Listed,
    is_current: bool,
    store: &Entity<Store>,
    cx: &App,
) -> Button {
    let colors = Colors::of(cx);
    let (title, folder) = (visible(row.title.clone()), visible(folder.clone()));
    let short = match title.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}…", &title[..end]),
        None => title.to_string(),
    };
    // Only what is worth a glance has a mark.
    let mark = match row.status {
        Status::Idle => div().size_4().flex_none(),
        status => status_mark(status, cx),
    };
    let is_leaving = store.read(cx).is_leaving(row);
    let (store, row) = (store.clone(), row.clone());
    Button::new(id)
        .disabled(is_leaving)
        .ghost()
        .flex_none()
        .w(px(40.))
        .h(px(30.))
        .p_0()
        .rounded(px(12.))
        .text_color(if is_current { colors.look.foreground } else { colors.look.subtle })
        .when(is_current, |button| button.bg(colors.current))
        .aria_selected(is_current)
        .accessibility_label(format!("{position} {title} ({folder}), {}", row.status.label()))
        .tooltip(format!("{short} · {folder}"))
        .tooltip_placement(Placement::Right)
        .child(
            div()
                .flex()
                .items_center()
                .gap_px()
                .text_size(META)
                .line_height(MICRO_LINE)
                .font_weight(FontWeight::MEDIUM)
                .child(mark)
                .child(div().min_w(px(16.)).child(position.to_string())),
        )
        .on_click(move |_, _, cx| store.update(cx, |store, cx| store.open_row(&row, cx)))
}
