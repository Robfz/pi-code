//! The window's areas, each an entity that observes the store.

mod agent_state;
mod blocks;
pub mod clock;
pub mod closed;
mod composer;
mod confirmation;
mod context_meter;
mod conversation_row;
pub mod delete_dialog;
mod dialogs;
pub mod diff;
mod dock;
mod extension_ui;
mod header;
pub mod images;
mod jump_to_end;
mod keyboard;
pub mod lines;
mod linkify;
pub mod look;
pub mod markdown;
mod model_picker;
pub mod palette;
pub mod panels;
mod project_picker;
mod queue;
mod ref_text;
pub mod review;
mod scroll_box;
mod session_dialogs;
mod session_menu;
pub mod settings;
pub mod shortcuts_help;
mod sidebar;
pub mod start_screen;
mod step_line;
mod syntax;
pub mod title_bar;
pub mod tool_line;
mod transcript;
pub mod worktree_dialogs;

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::base::GlobalState;
use gpui_kit::component::dialog::DialogId;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, v_flex};
use gpui_kit::*;

use crate::visible::visible_lines;
pub use blocks::{body_card, selectable};
#[cfg(test)]
pub use dialogs::TYPING_PAUSE;
pub use dock::Dock;
pub use extension_ui::{Notices, window_title};
pub use header::{HEADER_HEIGHT, Header};
pub use jump_to_end::JumpToEnd;
pub use keyboard::Keyboard;
pub use project_picker::ProjectPicker;
pub use review::ReviewPane;
pub use scroll_box::ScrollBox;
pub use sidebar::Sidebar;
pub use step_line::{StepLine, working_dots};
pub use transcript::Transcript;

const COLUMN: Pixels = px(736.);

/// Centres `content` in the column that the header, the transcript and the dock share. Laid out as
/// blocks: every row of the transcript is in one, and flex boxes in each other cost the most there.
fn column(content: impl IntoElement) -> Div {
    div().w_full().child(div().w_full().max_w(COLUMN).mx_auto().px_6().child(content))
}

/// How wide what is in the column is.
fn column_width(window: &Window, cx: &App) -> Pixels {
    COLUMN.min(panels::main_width(window, cx)) - px(48.)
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

/// Whether a dialog, a popover or a menu is open over the window. What comes up under it doesn't take the focus:
/// it gets it from the dock, once that is closed. The kit counts its open popovers and menus as a deferred context.
pub fn has_overlay(window: &mut Window, cx: &mut App) -> bool {
    window.has_active_dialog(cx) || GlobalState::is_in_deferred_context(cx)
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

/// The dialog that a view is in. The view closes this one, and never what came over it since, nor what is under
/// it while it goes.
#[derive(Clone, Default)]
struct OwnDialog(Rc<Cell<Option<DialogId>>>);

impl OwnDialog {
    /// It has its id only once it is open.
    fn is(&self, id: DialogId) {
        self.0.set(Some(id));
    }

    fn close(&self, window: &mut Window, cx: &mut App) {
        if let Some(id) = self.0.get() {
            window.close_dialog_by_id(id, cx);
        }
    }
}

/// Shows a failure of something the user asked for. It can quote anyone's text.
pub fn show_error(error: impl ToString, window: &mut Window, cx: &mut App) {
    window.push_notification(Notification::error(visible_lines(&error.to_string())), cx);
}

/// How often each of these views was rendered in this test.
#[cfg(test)]
pub mod renders {
    use std::cell::{Cell, RefCell};

    thread_local! {
        pub static HEADER: Cell<usize> = const { Cell::new(0) };
        pub static SIDEBAR: Cell<usize> = const { Cell::new(0) };
        /// The items of the sidebar that were laid out.
        pub static SIDEBAR_ROWS: Cell<usize> = const { Cell::new(0) };
        pub static TRANSCRIPT: Cell<usize> = const { Cell::new(0) };
        pub static REVIEW: Cell<usize> = const { Cell::new(0) };
        /// Whether the tab that the review pane last drew was reading.
        pub static READING: Cell<bool> = const { Cell::new(false) };
        /// The Tree tab, its rows, and how often it was made of the session's entries.
        pub static TREE: Cell<usize> = const { Cell::new(0) };
        pub static TREE_ROWS: Cell<usize> = const { Cell::new(0) };
        pub static TREES: Cell<usize> = const { Cell::new(0) };
        /// The rows of a stack of files.
        pub static STACK_ROWS: Cell<usize> = const { Cell::new(0) };
        pub static ROWS: Cell<usize> = const { Cell::new(0) };
        /// The seconds that the transcript waited for, to draw rows that count them.
        pub static TICKS: Cell<usize> = const { Cell::new(0) };
        /// The rows of code, output and diffs.
        pub static LINES: Cell<usize> = const { Cell::new(0) };
        /// The lines of them that were found a place.
        pub static WRAPPED: Cell<usize> = const { Cell::new(0) };
        /// The images whose pixels are held.
        pub static IMAGES: Cell<usize> = const { Cell::new(0) };
        /// The nodes of Markdown parsed, and the code blocks coloured.
        pub static PARSED: Cell<usize> = const { Cell::new(0) };
        pub static HIGHLIGHTED: Cell<usize> = const { Cell::new(0) };
        /// What was downloaded, and the file that every download gives.
        pub static DOWNLOADS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
        pub static DOWNLOADED: RefCell<Option<Vec<u8>>> = const { RefCell::new(None) };
    }

    /// Stands for the network.
    pub fn download(url: &str) -> Option<Option<Vec<u8>>> {
        DOWNLOADS.with_borrow_mut(|urls| urls.push(url.to_owned()));
        Some(DOWNLOADED.with_borrow(Clone::clone))
    }

    pub fn count(view: &'static std::thread::LocalKey<Cell<usize>>) {
        view.set(view.get() + 1);
    }
}
