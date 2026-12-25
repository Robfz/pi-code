//! The window's areas, each an entity that observes the store.

mod context_meter;
mod dock;
mod header;
mod model_picker;
mod session_dialogs;
mod session_menu;
mod sidebar;
mod status;
mod transcript;

pub use dock::Dock;
pub use header::Header;
pub use sidebar::Sidebar;
pub use transcript::Transcript;

/// The last two segments of a path.
fn folder(cwd: &str) -> String {
    let segments: Vec<&str> = cwd.rsplit('/').filter(|s| !s.is_empty()).take(2).collect();
    segments.into_iter().rev().collect::<Vec<_>>().join("/")
}
