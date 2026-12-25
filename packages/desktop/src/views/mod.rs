//! The window's areas, each an entity that observes the store.

mod agent_state;
mod clock;
mod composer;
mod context_meter;
mod dialogs;
mod dock;
mod extension_ui;
mod header;
mod jump_to_end;
mod linkify;
mod live_status;
mod model_picker;
mod project_picker;
mod queue;
mod session_dialogs;
mod session_list;
mod session_menu;
mod sidebar;
mod transcript;

use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::*;

#[cfg(test)]
pub use dialogs::TYPING_PAUSE;
pub use dock::Dock;
pub use extension_ui::{Notices, window_title};
pub use header::{HEADER_HEIGHT, Header};
pub use jump_to_end::JumpToEnd;
pub use project_picker::ProjectPicker;
pub use sidebar::{SIDEBAR_WIDTH, SearchSessions, Sidebar};
pub use transcript::Transcript;

/// Centres `content` in the column that the header, the transcript and the dock share.
fn column(content: impl IntoElement) -> Div {
    h_flex().w_full().justify_center().px_6().child(div().w_full().max_w(px(688.)).min_w_0().child(content))
}

/// A raised surface of the dock: the composer, or a question to the user.
fn card(cx: &App) -> Div {
    let theme = cx.theme();
    v_flex()
        .w_full()
        .rounded(px(16.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.popover)
        .text_color(theme.popover_foreground)
        .shadow_lg()
}

/// A status colour as text: the theme's are for dots and fills, too light for text on a light
/// background.
fn text_tone(color: Hsla, cx: &App) -> Hsla {
    if cx.theme().is_dark() { color } else { Hsla { l: color.l * 0.65, ..color } }
}

/// Why something the user asked for didn't work, announced to assistive technology.
pub fn error_text(error: SharedString, cx: &App) -> impl IntoElement + Styled + use<> {
    div()
        .id("error")
        .test_support()
        .role(Role::Alert)
        .aria_label(error.clone())
        .flex_none()
        .text_color(text_tone(cx.theme().danger, cx))
        .child(error)
}

/// Shows a failure of something the user asked for.
pub fn show_error(error: impl ToString, window: &mut Window, cx: &mut App) {
    window.push_notification(Notification::error(error.to_string()), cx);
}

/// The last two segments of a path.
pub fn folder(cwd: &str) -> String {
    let segments: Vec<&str> = cwd.rsplit('/').filter(|s| !s.is_empty()).take(2).collect();
    segments.into_iter().rev().collect::<Vec<_>>().join("/")
}

/// How often each of these views was rendered in this test.
#[cfg(test)]
pub mod renders {
    use std::cell::Cell;

    thread_local! {
        pub static HEADER: Cell<usize> = const { Cell::new(0) };
        pub static SIDEBAR: Cell<usize> = const { Cell::new(0) };
        pub static TRANSCRIPT: Cell<usize> = const { Cell::new(0) };
    }

    pub fn count(view: &'static std::thread::LocalKey<Cell<usize>>) {
        view.set(view.get() + 1);
    }
}
