//! The sizes and colours that `docs/design/09-ui-overhaul.md` names, for the transcript. Colours are
//! taken from the kit's theme here and nowhere else, so another palette is set in one place.

use std::sync::Arc;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::highlighter::HighlightTheme;
use gpui_kit::*;
use pi_code_client::protocol::PrState;

use super::text_tone;

/// A step line, and a card's header.
pub const ROW: Pixels = px(36.);
/// Between the column's edge and what is in a step line or a card.
pub const INSET: Pixels = px(16.);
/// The icon column of step lines and cards.
pub const ICON: Pixels = px(16.);
pub const LEAD_GAP: Pixels = px(12.);
/// What a group's steps are moved in by: their icons are under its label.
pub const LEAD: Pixels = px(28.);
/// Where the labels of step lines and the texts under them start.
pub const LABEL_COLUMN: Pixels = px(44.);
pub const SMALL_ICON: Pixels = px(14.);

/// Prose: messages and answers.
pub const BODY: Pixels = px(16.);
pub const BODY_LINE: Pixels = px(24.);
pub const STEP: Pixels = px(14.);
pub const STEP_LINE: Pixels = px(20.);
/// Durations, the footer.
pub const META: Pixels = px(13.);
/// Paths, the counts of a diff.
pub const MICRO: Pixels = px(12.);
pub const MICRO_LINE: Pixels = px(16.);
const MONO: Pixels = px(12.5);

/// The colour roles.
pub struct Look {
    pub foreground: Hsla,
    /// Verbs and commands.
    pub subtle: Hsla,
    /// Labels and meta.
    pub muted: Hsla,
    /// Icons, directories and timers.
    pub faint: Hsla,
    /// Cards on the page.
    pub fill: Hsla,
    /// Code blocks.
    pub card: Hsla,
    /// Behind inline code.
    pub chip: Hsla,
    pub hover: Hsla,
    pub hairline: Hsla,
    pub user_message: Hsla,
    /// What is live.
    pub accent: Hsla,
    /// Behind a button that is on.
    pub accent_soft: Hsla,
    /// Raised over a tint, as the tab shown is over the others.
    pub raised: Hsla,
    /// Links and line references.
    pub link: Hsla,
    /// Finished and added, as an icon, a bar or a tint. As text, `added`.
    pub done: Hsla,
    /// Failed and deleted, as an icon, a bar or a tint. As text, `error_text` and `removed`.
    pub error: Hsla,
    pub error_text: Hsla,
    pub error_soft: Hsla,
    /// Of diffs, as text.
    pub added: Hsla,
    pub removed: Hsla,
    pub ultraspawn: Hsla,
    /// Behind selected text.
    pub selection: Hsla,
    pub mono_font: SharedString,
}

impl Look {
    pub fn of(cx: &App) -> Self {
        let theme = cx.theme();
        let (foreground, muted) = (theme.foreground, theme.muted_foreground);
        let by_mode = |light: f32, dark: f32| if theme.is_dark() { dark } else { light };
        let accent = Hsla { s: 0.4, l: by_mode(0.45, 0.6), ..theme.blue };
        let accent_soft = accent.opacity(by_mode(0.12, 0.2));
        Self {
            foreground,
            subtle: foreground.opacity(by_mode(0.85, 0.8)),
            muted,
            faint: muted.opacity(by_mode(0.8, 0.6)),
            fill: foreground.opacity(by_mode(0.04, 0.07)),
            card: theme.background.blend(foreground.opacity(by_mode(0., 0.02))),
            chip: foreground.opacity(by_mode(0.065, 0.075)),
            hover: foreground.opacity(0.05),
            hairline: theme.border,
            user_message: accent_soft,
            accent,
            accent_soft,
            raised: theme.popover.blend(foreground.opacity(by_mode(0., 0.16))),
            link: theme.blue,
            done: theme.success,
            error: theme.danger,
            error_text: text_tone(theme.danger, cx),
            error_soft: theme.danger.opacity(by_mode(0.12, 0.16)),
            added: text_tone(theme.success, cx),
            removed: text_tone(theme.danger, cx),
            ultraspawn: text_tone(theme.magenta, cx),
            selection: theme.selection,
            mono_font: theme.mono_font_family.clone(),
        }
    }

    /// The state of a pull request as text, as GitHub colours it: green, purple and red.
    pub fn pr_state(&self, state: PrState) -> Hsla {
        match state {
            PrState::Open => self.added,
            PrState::Merged => self.ultraspawn,
            PrState::Closed => self.removed,
        }
    }

    /// The colours of code.
    pub fn syntax(cx: &App) -> Arc<HighlightTheme> {
        cx.theme().highlight_theme.clone()
    }

    /// Commands, code and file names.
    pub fn mono<E: Styled>(&self, element: E) -> E {
        element.font_family(self.mono_font.clone()).text_size(MONO).line_height(STEP_LINE)
    }
}
