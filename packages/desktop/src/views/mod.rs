//! The window's areas, each an entity that observes the store.

mod dock;
mod header;
mod project_picker;
mod session_list;
mod sidebar;
mod status;
mod transcript;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

pub use dock::Dock;
pub use header::Header;
pub use sidebar::Sidebar;
pub use transcript::Transcript;

/// Why something the user asked for didn't work, announced to assistive technology.
fn error_text(error: SharedString, cx: &App) -> impl IntoElement + Styled + use<> {
    div()
        .id("error")
        .test_support()
        .role(Role::Alert)
        .aria_label(error.clone())
        .flex_none()
        .text_color(cx.theme().danger)
        .child(error)
}

/// The last two segments of a path.
pub fn folder(cwd: &str) -> String {
    let segments: Vec<&str> = cwd.rsplit('/').filter(|s| !s.is_empty()).take(2).collect();
    segments.into_iter().rev().collect::<Vec<_>>().join("/")
}
