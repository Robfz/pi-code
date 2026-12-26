//! What extensions show around the composer and the window: widgets, statuses, notices, the title.

use std::collections::HashSet;

use gpui_kit::component::notification::Notification;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::*;
use pi_code_client::live::Notice;
use pi_code_client::session::Session;

use crate::ansi::strip_ansi;
use crate::store::Store;
use crate::visible::visible;

/// The `setWidget` blocks of one placement (`aboveEditor` or `belowEditor`).
pub fn widgets(placement: &'static str, session: &Session, cx: &App) -> Option<impl IntoElement + use<>> {
    let theme = cx.theme();
    let blocks: Vec<_> = session
        .live
        .widgets
        .iter()
        .filter(|(_, widget)| widget.placement == placement)
        .map(|(key, widget)| {
            let text = strip_ansi(&widget.lines.join("\n"));
            div()
                .id(SharedString::from(key.clone()))
                .role(Role::Label)
                .aria_label(text.clone())
                .test_support()
                .overflow_x_scroll()
                .rounded(theme.radius_lg)
                .bg(theme.muted.opacity(0.4))
                .px_2p5()
                .py_1p5()
                .font_family(theme.mono_font_family.clone())
                .text_xs()
                .whitespace_nowrap()
                .child(text)
        })
        .collect();
    (!blocks.is_empty()).then(|| v_flex().id(placement).pb_2().gap_1().children(blocks))
}

/// The `setStatus` chips.
pub fn statuses(session: &Session) -> Option<impl IntoElement + use<>> {
    let chips: Vec<_> = session
        .live
        .statuses
        .iter()
        .map(|(key, status)| {
            let (key, status) = (SharedString::from(key.clone()), strip_ansi(status));
            div()
                .id(key.clone())
                .role(Role::Label)
                .aria_label(status.clone())
                .test_support()
                .max_w_full()
                .child(Tag::secondary().rounded_full().child(div().truncate().child(status)))
                .tooltip(move |window, cx| Tooltip::new(key.clone()).build(window, cx))
        })
        .collect();
    (!chips.is_empty()).then(|| h_flex().id("statuses").flex_wrap().px_2().pb_2().gap_1().children(chips))
}

/// Shows each `notify` of the open conversation as a toast. Those already in the snapshot it was
/// opened with are history.
#[derive(Default)]
pub struct Notices {
    /// Ids of the open conversation's notices, once its snapshot landed.
    seen: Option<HashSet<String>>,
}

impl Notices {
    pub fn show_new(&mut self, store: &Entity<Store>, window: &mut Window, cx: &mut App) {
        let Some(session) = store.read(cx).session() else {
            self.seen = None;
            return;
        };
        let notices = &session.live.notices;
        let fresh: Vec<Notice> = match &self.seen {
            Some(seen) => notices.iter().filter(|notice| !seen.contains(&notice.id)).cloned().collect(),
            None => Vec::new(),
        };
        if self.seen.is_some() && fresh.is_empty() {
            return;
        }
        self.seen = Some(notices.iter().map(|notice| notice.id.clone()).collect());
        for notice in fresh {
            let message = strip_ansi(&notice.message);
            let toast = match notice.kind.as_str() {
                "error" => Notification::error(message),
                "warning" => Notification::warning(message),
                _ => Notification::info(message),
            };
            window.push_notification(toast, cx);
        }
    }
}

/// The window's title: the one an extension set, else the conversation's name or folder.
pub fn window_title(store: &Store) -> String {
    const APP: &str = "Pi Code";
    let Some(session) = store.session() else { return APP.into() };
    if let Some(title) = session.live.title.as_ref().filter(|title| !title.is_empty()) {
        return visible(strip_ansi(title)).into();
    }
    let agent = &session.agent;
    let folder = || agent.cwd.rsplit('/').find(|segment| !segment.is_empty());
    match agent.session_name.as_deref().or_else(folder) {
        Some(name) => format!("{} · {APP}", visible(name.to_owned())),
        None => APP.into(),
    }
}
