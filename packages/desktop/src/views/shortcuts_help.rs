//! The dialog with the keys of every command that has some (`commands::COMMANDS`).

use std::cell::Cell;

use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::*;

use super::keyboard::OnlyDialog;
use crate::commands::{COMMANDS, LEADER, Listing, Section};

struct Help {
    /// The dialog's first button would have it, with a ring around it.
    focus: FocusHandle,
}

/// Opens the help, or closes it.
pub fn toggle(window: &mut Window, cx: &mut App) {
    let focus = Cell::new(true);
    OnlyDialog::toggle(
        window,
        cx,
        |_, cx| cx.new(|cx| Help { focus: cx.focus_handle() }),
        move |dialog, help, window, cx| {
            if focus.replace(false) {
                help.read(cx).focus.clone().focus(window, cx);
            }
            dialog.title("Keyboard shortcuts").child(help.clone())
        },
    );
}

/// The keys to press in turn.
pub(super) fn keys(shortcut: &[&'static str]) -> Div {
    h_flex().flex_none().gap_1().children(shortcut.iter().map(|key| Kbd::label(*key)))
}

fn command(listing: &Listing) -> impl IntoElement {
    let shortcuts = listing.shortcuts();
    let spoken: Vec<_> = shortcuts.iter().map(|keys| keys.join(" ")).collect();
    h_flex()
        .id(listing.title)
        .role(Role::ListItem)
        .aria_label(format!("{}: {}", listing.title, spoken.join(", ")))
        .test_support()
        .justify_between()
        .gap_4()
        .py_1()
        .child(listing.title)
        .child(h_flex().flex_none().gap_3().children(shortcuts.iter().map(|shortcut| keys(shortcut))))
}

impl Render for Help {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let words = |text: &'static str| div().child(text);
        let intro = h_flex()
            .flex_wrap()
            .gap_1()
            .text_color(muted)
            .child(words("Press"))
            .child(Kbd::label(LEADER))
            .child(words("then a key, with or without ⌘ held."))
            .child(Kbd::label("Esc"))
            .child(words("cancels."));
        let sections = [Section::Conversations, Section::View, Section::Help].map(|section| {
            let title =
                div().text_xs().font_weight(FontWeight::MEDIUM).text_color(muted).child(section.title());
            let commands = COMMANDS
                .iter()
                .filter(|listing| listing.section == section && !listing.shortcuts().is_empty());
            v_flex().child(title.pb_1()).children(commands.map(command))
        });
        v_flex().track_focus(&self.focus).gap_4().text_sm().child(intro).children(sections)
    }
}
