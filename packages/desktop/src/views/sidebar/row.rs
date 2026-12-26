//! A conversation in the sidebar.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Icon, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::overview::RowItem;

use super::{Ask, Colors, is_focus_shown, opener};
use crate::format::relative_time;
use crate::store::Store;
use crate::views::conversation_row::{meta_line, status_mark};
use crate::views::look::{MICRO, MICRO_LINE, STEP, STEP_LINE};
use crate::visible::visible;

/// The hover group of a row.
const ROW: &str = "row";
/// Of the row in its group, and twice that under a checkout.
const INDENT: Pixels = px(12.);

/// Its title, where it is and its status, which is its name to a screen reader.
fn name(item: &RowItem) -> String {
    let (title, place) = (visible(item.row.title.clone()), visible(item.meta().rest));
    let parts = [title.as_ref(), place.as_ref(), item.row.status.label()];
    parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ")
}

/// Two lines that open the conversation. The button that deletes it takes the place of the time on the open
/// conversation, and on the one with the pointer or the focus.
pub fn render(
    id: SharedString,
    item: &RowItem,
    focus: &FocusHandle,
    now: f64,
    store: &Entity<Store>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let colors = Colors::of(cx);
    let row = &item.row;
    let (is_ending, is_leaving) = (store.read(cx).is_ending(row), store.read(cx).is_leaving(row));
    let shows_delete = item.is_current || is_ending || is_focus_shown(focus, window, cx);
    let time = div()
        .flex_none()
        .pl_2()
        .text_color(colors.look.faint)
        .map(|time| match shows_delete {
            true => time.invisible(),
            false => time.group_hover(ROW, |time| time.invisible()),
        })
        .child(relative_time(row.recency.at, now));
    let lines = v_flex()
        .flex_1()
        .min_w_0()
        .gap_1()
        .child(
            div()
                .text_size(STEP)
                .line_height(STEP_LINE)
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.look.foreground)
                .truncate()
                .child(visible(row.title.clone())),
        )
        .child(
            h_flex()
                .text_size(MICRO)
                .line_height(MICRO_LINE)
                .text_color(colors.look.muted)
                .child(meta_line(item.meta(), row.status, cx).flex_1())
                .child(time),
        );
    let open = opener("open", name(item), cx)
        .role(Role::ListItem)
        .aria_selected(item.is_current)
        .disabled(!row.is_openable() || is_leaving)
        .styles(|styles| styles.disabled(|style| style.opacity(0.6)))
        .size_full()
        .items_start()
        .gap_3()
        .p(px(7.))
        .child(h_flex().h(STEP_LINE).flex_none().child(status_mark(row.status, cx)))
        .child(lines)
        .on_click({
            let (store, row) = (store.clone(), row.clone());
            move |_, _, cx| store.update(cx, |store, cx| store.open_row(&row, cx))
        });
    let title = visible(row.title.clone());
    let delete = Button::new("delete")
        .ghost()
        .small()
        .icon(Icon::new(if is_ending { IconName::LoaderCircle } else { IconName::Close }).xsmall())
        .text_color(colors.look.muted)
        .accessibility_label(format!("Delete {title} ({})", visible(item.folder.clone())))
        .disabled(is_ending)
        .on_click({
            let (store, row) = (store.clone(), row.clone());
            move |_, window, cx| {
                if let Some(target) = store.read(cx).delete_target(&row) {
                    Ask::Delete(target, title.clone()).open(&store, window, cx);
                }
            }
        });
    // What is under the button isn't pressed with it.
    let delete = div()
        .absolute()
        .right(px(6.))
        .bottom(px(6.))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .when(!shows_delete, |delete| delete.opacity(0.).group_hover(ROW, |delete| delete.opacity(1.)))
        .child(delete);
    div()
        .size_full()
        .pl(INDENT * f32::from(item.depth))
        .child(
            div()
                .id(id)
                .group(ROW)
                .track_focus(focus)
                .relative()
                .size_full()
                .rounded(px(12.))
                .map(|row| match item.is_current {
                    true => row.bg(colors.current),
                    false => row.hover(|row| row.bg(colors.look.chip)),
                })
                .child(open)
                .child(delete),
        )
        .into_any_element()
}
