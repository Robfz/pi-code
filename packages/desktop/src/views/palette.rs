//! The palette, "Search or jump": finds conversations, folders and commands.

use gpui_kit::*;

use super::SearchSessions;
use crate::store::Store;

/// Opens the palette, or closes it.
pub fn toggle(_store: &Entity<Store>, window: &mut Window, cx: &mut App) {
    // The sidebar has the search.
    window.dispatch_action(Box::new(SearchSessions), cx);
}
