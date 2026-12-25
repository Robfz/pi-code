//! The window's areas, each an entity that observes the store.

mod composer;
mod dock;
mod header;
mod queue;
mod sidebar;
mod status;
mod transcript;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::{App, Window};

pub use dock::Dock;
pub use header::Header;
pub use sidebar::Sidebar;
#[cfg(test)]
pub use transcript::RENDERS;
pub use transcript::Transcript;

/// Shows a failure of something the user asked for.
fn show_error(error: impl ToString, window: &mut Window, cx: &mut App) {
    window.push_notification(Notification::error(error.to_string()), cx);
}

/// The last two segments of a path.
fn folder(cwd: &str) -> String {
    let segments: Vec<&str> = cwd.rsplit('/').filter(|s| !s.is_empty()).take(2).collect();
    segments.into_iter().rev().collect::<Vec<_>>().join("/")
}
