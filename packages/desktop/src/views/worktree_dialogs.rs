//! The dialogs that make a worktree and remove one.

use gpui_kit::*;

use crate::store::Store;

/// Asks for the name and branch of a new worktree in the repository `repo` (`Group::path`), called `label`, makes
/// it and shows the conversation that starts there.
pub fn open_new(
    _repo: String,
    _label: SharedString,
    _store: &Entity<Store>,
    _window: &mut Window,
    _cx: &mut App,
) {
}

/// Asks whether to remove the worktree at `path`, called `label`, and has `Store::remove_worktree` do it. Asks
/// again when changes would be lost.
pub fn confirm_remove(
    _path: String,
    _label: SharedString,
    _store: &Entity<Store>,
    _window: &mut Window,
    _cx: &mut App,
) {
}
