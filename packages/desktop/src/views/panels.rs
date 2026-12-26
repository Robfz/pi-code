//! The room beside the sidebar: the conversation and the review pane, side by side in equal parts. In a
//! narrow window the pane, while it is open, is in the conversation's place.

use gpui_kit::*;

/// The sidebar with its lists, and as a strip, which has room for the window's buttons.
const SIDEBAR: Pixels = px(280.);
const STRIP: Pixels = px(80.);

/// Narrower, a window has room for one of them.
const BOTH: Pixels = px(1024.);

pub fn is_narrow(window: &Window) -> bool {
    window.viewport_size().width < BOTH
}

/// The widths of the sidebar, the conversation and the pane. None for one that isn't shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panels {
    pub sidebar: Pixels,
    pub main: Option<Pixels>,
    pub pane: Option<Pixels>,
}

impl Global for Panels {}

impl Panels {
    pub fn of(window: &Window, sidebar_open: bool, pane_open: bool) -> Self {
        let sidebar = if sidebar_open { SIDEBAR } else { STRIP };
        let room = window.viewport_size().width - sidebar;
        let (main, pane) = match pane_open {
            false => (Some(room), None),
            true if is_narrow(window) => (None, Some(room)),
            true => {
                let pane = (room / 2.).floor();
                (Some(room - pane), Some(pane))
            }
        };
        Self { sidebar, main, pane }
    }
}

/// How wide the conversation is.
pub fn main_width(window: &Window, cx: &App) -> Pixels {
    let panels = cx.try_global::<Panels>().copied().unwrap_or_else(|| Panels::of(window, true, false));
    panels.main.unwrap_or_else(|| window.viewport_size().width - panels.sidebar)
}
