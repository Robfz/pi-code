//! What is in the place of the conversation that was on screen when its agent went (`Store::closed`).

use gpui_kit::*;

use super::start_screen;
use crate::store::{Closed, Store};

/// `Store::can_reopen` says whether to offer `Store::reopen`, and `Store::opening` whether that is on its way.
pub fn render(_closed: &Closed, store: &Entity<Store>, cx: &App) -> AnyElement {
    start_screen::render(store, cx)
}
