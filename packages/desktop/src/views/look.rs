//! The sizes and colours that `docs/design/09-ui-overhaul.md` names, for the transcript. Colours are
//! those of the palette shown (`palettes.rs`), and in the kit's own palette made from its theme.

use std::sync::Arc;

use gpui_kit::component::highlighter::HighlightTheme;
use gpui_kit::component::{ActiveTheme as _, ThemeColor};
use gpui_kit::*;
use pi_code_client::protocol::PrState;

use crate::palettes::{self, Palette, Tokens};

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
    /// The review pane.
    pub side: Hsla,
    /// Behind inline code.
    pub chip: Hsla,
    pub hover: Hsla,
    pub hairline: Hsla,
    pub user_message: Hsla,
    /// What is live.
    pub accent: Hsla,
    pub accent_text: Hsla,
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
    /// Waits for the user, as an icon or a dot. As text, `waiting_text`.
    pub waiting: Hsla,
    pub waiting_text: Hsla,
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
        Self::new(palettes::shown(cx), theme, theme.is_dark(), theme.mono_font_family.clone())
    }

    /// The roles in `tokens`, or without them in the kit's own colours. `colors` are the kit's in that palette.
    fn new(tokens: Option<&Tokens>, colors: &ThemeColor, is_dark: bool, mono_font: SharedString) -> Self {
        let by_mode = |light: f32, dark: f32| if is_dark { dark } else { light };
        let ThemeColor { foreground, muted_foreground: muted, background, .. } = *colors;
        let fill = foreground.opacity(by_mode(0.04, 0.07));
        let raised = palettes::raised(colors.popover, foreground, is_dark);
        let (hairline, selection) = (colors.border, colors.selection);
        let Some(tokens) = tokens else {
            // The kit's status colours are for dots and fills, too light for text on a light background.
            let as_text = |color: Hsla| Hsla { l: color.l * by_mode(0.65, 1.), ..color };
            let accent = Hsla { s: 0.4, l: by_mode(0.45, 0.6), ..colors.blue };
            let accent_soft = accent.opacity(by_mode(0.12, 0.2));
            return Self {
                foreground,
                subtle: foreground.opacity(by_mode(0.85, 0.8)),
                muted,
                faint: muted.opacity(by_mode(0.8, 0.6)),
                fill,
                card: background.blend(foreground.opacity(by_mode(0., 0.02))),
                side: background,
                chip: foreground.opacity(by_mode(0.065, 0.075)),
                hover: foreground.opacity(0.05),
                hairline,
                user_message: accent_soft,
                accent,
                accent_text: accent,
                accent_soft,
                raised,
                link: colors.blue,
                done: colors.success,
                error: colors.danger,
                error_text: as_text(colors.danger),
                error_soft: colors.danger.opacity(by_mode(0.12, 0.16)),
                waiting: colors.warning,
                waiting_text: as_text(colors.warning),
                added: as_text(colors.success),
                removed: as_text(colors.danger),
                ultraspawn: as_text(colors.magenta),
                selection,
                mono_font,
            };
        };
        Self {
            foreground,
            subtle: tokens.subtle_foreground,
            muted,
            faint: tokens.faint_foreground,
            fill,
            card: tokens.card,
            side: tokens.surface_side,
            chip: tokens.chip,
            hover: tokens.accent,
            hairline,
            user_message: tokens.user_message,
            accent: tokens.brand,
            accent_text: tokens.brand_text,
            accent_soft: tokens.brand.opacity(by_mode(0.12, 0.2)),
            raised,
            link: tokens.link,
            done: tokens.status_done,
            error: tokens.destructive,
            error_text: tokens.status_error_text,
            error_soft: tokens.destructive.opacity(by_mode(0.14, 0.18)),
            waiting: tokens.status_input,
            waiting_text: tokens.status_input_text,
            added: tokens.status_done_text,
            removed: tokens.status_error_text,
            ultraspawn: tokens.ultraspawn,
            selection,
            mono_font,
        }
    }

    /// The page of a palette, and the colours that tell it from the others: its accent, links, what is
    /// finished, and ultraspawns.
    pub fn swatch(palette: &Palette, is_dark: bool) -> (Hsla, [Hsla; 4]) {
        let tokens = palette.tokens(is_dark);
        let own = if is_dark { ThemeColor::dark() } else { ThemeColor::light() };
        let look = Self::new(tokens, &own, is_dark, SharedString::default());
        let page = tokens.map_or(own.background, |tokens| tokens.background);
        (page, [look.accent, look.link, look.done, look.ultraspawn])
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
