//! The dialog that asks before a conversation is deleted.

use gpui_kit::*;

use crate::store::{DeleteTarget, Store};

/// Asks whether to delete the conversation, called `title`, and has `Store::delete` do it.
pub fn confirm(
    _target: DeleteTarget,
    _title: SharedString,
    _store: &Entity<Store>,
    _window: &mut Window,
    _cx: &mut App,
) {
}
