//! The top of the window. The app draws up to its edge, so the first row of what is there, the sidebar's and the
//! headers', is in the place of a title bar: the window's own buttons are in it, and it moves the window.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::base::GlobalState;
use gpui_kit::*;

use super::HEADER_HEIGHT;

/// Where the window's buttons are, in the middle of the row's height.
const BUTTONS: Point<Pixels> = Point { x: px(12.), y: px(19.) };
/// Where they end, with some room after them.
const BUTTONS_END: Pixels = px(84.);

pub fn options() -> TitlebarOptions {
    TitlebarOptions { title: None, appears_transparent: true, traffic_light_position: Some(BUTTONS) }
}

/// How much the window's buttons take of the row's start. In fullscreen they aren't there.
pub fn buttons_end(window: &Window) -> Option<Pixels> {
    (!window.is_fullscreen()).then_some(BUTTONS_END)
}

/// A row that moves the window where it has no control, and zooms it at a double click there. The kit's zooms it
/// at one on a control too.
pub fn title_bar(window: &mut Window, cx: &mut App) -> Stateful<Div> {
    // The clicks up to a press that no control took, until it is over.
    let pressed = window.use_keyed_state("pressed", cx, |_, _| Rc::new(Cell::new(None))).read(cx).clone();
    let [down, out, moved, up] = std::array::from_fn(|_| pressed.clone());
    div()
        .id("title-bar")
        .w_full()
        .h(HEADER_HEIGHT)
        .flex_none()
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            // As controls do.
            down.set((!window.default_prevented()).then_some(event.click_count));
            GlobalState::suppress_text_selection(cx);
        })
        .on_mouse_down_out(move |_, _, _| out.set(None))
        .on_mouse_move(move |event, window, _| {
            if event.pressed_button == Some(MouseButton::Left) && moved.take().is_some() {
                window.start_window_move();
            }
        })
        .on_mouse_up(MouseButton::Left, move |_, window, _| {
            if up.take() == Some(2) {
                window.titlebar_double_click();
            }
        })
}
