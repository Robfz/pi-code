//! The room beside the sidebar: the conversation and the review pane, side by side in equal parts. In a
//! narrow window the pane, while it is open, is in the conversation's place.

use gpui_kit::*;

use super::sidebar::SIDEBAR_WIDTH;

/// Narrower, a window has room for one of them.
const BOTH: Pixels = px(1024.);

pub fn is_narrow(window: &Window) -> bool {
    window.viewport_size().width < BOTH
}

/// The widths of the conversation and the pane. None for one that isn't shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panels {
    pub main: Option<Pixels>,
    pub pane: Option<Pixels>,
}

impl Global for Panels {}

impl Panels {
    pub fn of(window: &Window, pane_open: bool) -> Self {
        let room = window.viewport_size().width - SIDEBAR_WIDTH;
        match pane_open {
            false => Self { main: Some(room), pane: None },
            true if is_narrow(window) => Self { main: None, pane: Some(room) },
            true => {
                let pane = (room / 2.).floor();
                Self { main: Some(room - pane), pane: Some(pane) }
            }
        }
    }
}

/// How wide the conversation is.
pub fn main_width(window: &Window, cx: &App) -> Pixels {
    let panels = cx.try_global::<Panels>().copied().unwrap_or_else(|| Panels::of(window, false));
    panels.main.unwrap_or_else(|| window.viewport_size().width - SIDEBAR_WIDTH)
}
