//! The palettes: the web client's, light and dark, which `oracle/palettes.ts` reads from its CSS, and GPUI, the
//! kit's own colours. `show` gives one to the kit's theme, and `views/look.rs` takes the roles that the kit
//! doesn't have from the one shown.

use std::rc::Rc;
use std::sync::LazyLock;

use gpui_kit::component::{Colorize as _, Theme, ThemeConfig, ThemeMode, ThemeRegistry};
use gpui_kit::{App, Global, Hsla, Rgba};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
pub struct Palette {
    /// As it is saved.
    pub id: String,
    pub label: String,
    /// None in the kit's.
    #[serde(flatten)]
    modes: Option<Modes>,
}

#[derive(Deserialize)]
struct Modes {
    light: Tokens,
    dark: Tokens,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(from = "Rgba")]
struct Color(Hsla);

impl From<Rgba> for Color {
    fn from(color: Rgba) -> Self {
        Self(color.into())
    }
}

/// Makes a struct of colours, each under its name in the web client's CSS.
macro_rules! tokens {
    ($($name:ident),+ $(,)?) => {
        #[derive(Deserialize)]
        #[serde(from = "TokensFile")]
        pub struct Tokens { $(pub $name: Hsla),+ }

        #[derive(Deserialize)]
        #[serde(rename_all = "kebab-case")]
        struct TokensFile { $($name: Color),+ }

        impl From<TokensFile> for Tokens {
            fn from(file: TokensFile) -> Self {
                Self { $($name: file.$name.0),+ }
            }
        }
    };
}

tokens! {
    background, surface_side, foreground, card, popover, popover_foreground, primary, primary_foreground,
    secondary, secondary_foreground, muted, muted_foreground, accent, accent_foreground, destructive, border,
    input, ring, sidebar, sidebar_foreground, brand, brand_text, user_message, chip, subtle_foreground,
    faint_foreground, link, status_input, status_input_text, status_done, status_done_text, status_error_text,
    ultraspawn, scrollbar_thumb, syntax_fg, syntax_keyword, syntax_string, syntax_function, syntax_comment,
    syntax_number, syntax_property, syntax_variable, syntax_type, syntax_punctuation,
}

/// In the order they are offered in. The first is the default.
pub static PALETTES: LazyLock<Vec<Palette>> = LazyLock::new(|| {
    let mut palettes: Vec<Palette> =
        serde_json::from_str(include_str!("palettes.json")).expect("the palettes can be read");
    palettes.push(Palette { id: "gpui".into(), label: "GPUI".into(), modes: None });
    palettes
});

/// The palette with this id, or the default.
pub fn named(id: &str) -> &'static Palette {
    PALETTES.iter().find(|palette| palette.id == id).unwrap_or(&PALETTES[0])
}

/// The palette that the kit's theme has.
struct Shown(&'static Palette);

impl Global for Shown {}

/// The colours of the palette shown. None while it is the kit's.
pub fn shown(cx: &App) -> Option<&'static Tokens> {
    cx.try_global::<Shown>()?.0.tokens(cx.global::<Theme>().is_dark())
}

/// Has the kit's theme take the palette's colours, light and dark. It shows them once its mode is set.
pub fn show(palette: &'static Palette, cx: &mut App) {
    let registry = ThemeRegistry::global(cx);
    let light = palette.theme(ThemeMode::Light).unwrap_or_else(|| registry.default_light_theme().clone());
    let dark = palette.theme(ThemeMode::Dark).unwrap_or_else(|| registry.default_dark_theme().clone());
    let theme = Theme::global_mut(cx);
    theme.light_theme = light;
    theme.dark_theme = dark;
    cx.set_global(Shown(palette));
}

/// On a button that is on, over the tint behind it and the others.
pub fn raised(popover: Hsla, foreground: Hsla, is_dark: bool) -> Hsla {
    popover.blend(foreground.opacity(if is_dark { 0.16 } else { 0. }))
}

impl Palette {
    pub fn tokens(&self, is_dark: bool) -> Option<&Tokens> {
        self.modes.as_ref().map(|modes| if is_dark { &modes.dark } else { &modes.light })
    }

    fn theme(&self, mode: ThemeMode) -> Option<Rc<ThemeConfig>> {
        let tokens = self.tokens(mode.is_dark())?;
        let mut config: ThemeConfig =
            serde_json::from_value(tokens.config()).expect("the kit reads the theme");
        config.name = self.label.clone().into();
        config.mode = mode;
        Some(Rc::new(config))
    }
}

impl Tokens {
    /// As a theme file of the kit, which derives the colours that aren't named from those that are.
    fn config(&self) -> serde_json::Value {
        let is_dark = self.background.l < self.foreground.l;
        let hex = |color: Hsla| color.to_hex();
        let style = |color: Hsla| json!({ "color": hex(color) });
        let clear = "#00000000";
        json!({
            "name": "",
            "colors": {
                "background": hex(self.background),
                "foreground": hex(self.foreground),
                "border": hex(self.border),
                "input.border": hex(self.input),
                "ring": hex(self.ring),
                "caret": hex(self.foreground),
                "link": hex(self.link),
                "selection.background": hex(self.brand.opacity(0.3)),
                "drop_target.background": hex(self.brand.opacity(0.25)),
                "primary.background": hex(self.primary),
                "primary.foreground": hex(self.primary_foreground),
                "secondary.background": hex(self.secondary),
                "secondary.foreground": hex(self.secondary_foreground),
                "muted.background": hex(self.muted),
                "muted.foreground": hex(self.muted_foreground),
                "accent.background": hex(self.accent),
                "accent.foreground": hex(self.accent_foreground),
                "popover.background": hex(self.popover),
                "popover.foreground": hex(self.popover_foreground),
                "sidebar.background": hex(self.sidebar),
                "sidebar.foreground": hex(self.sidebar_foreground),
                "danger.background": hex(self.destructive),
                "success.background": hex(self.status_done),
                "warning.background": hex(self.status_input),
                "scrollbar.background": clear,
                "scrollbar.thumb.background": hex(self.scrollbar_thumb),
                "switch.background": hex(self.input),
                "tab.background": clear,
                "tab.active.background": hex(raised(self.popover, self.foreground, is_dark)),
                "tab_bar.segmented.background": hex(self.muted),
                "base.red": hex(self.destructive),
                "base.green": hex(self.status_done),
                "base.blue": hex(self.link),
                "base.yellow": hex(self.status_input),
                "base.magenta": hex(self.ultraspawn),
            },
            // The web client's scopes (`code-highlighter.ts`), by the kit's names.
            "highlight": {
                "editor.foreground": hex(self.syntax_fg),
                "syntax": {
                    "attribute": style(self.syntax_property),
                    "boolean": style(self.syntax_keyword),
                    "comment": style(self.syntax_comment),
                    "comment.doc": style(self.syntax_comment),
                    "constant": style(self.syntax_variable),
                    "constructor": style(self.syntax_type),
                    "embedded": style(self.syntax_fg),
                    "emphasis": { "font_style": "italic" },
                    "emphasis.strong": { "font_weight": 700 },
                    "enum": style(self.syntax_type),
                    "function": style(self.syntax_function),
                    "keyword": style(self.syntax_keyword),
                    "label": style(self.syntax_variable),
                    "link_text": style(self.syntax_string),
                    "link_uri": style(self.syntax_string),
                    "number": style(self.syntax_number),
                    "operator": style(self.syntax_punctuation),
                    "preproc": style(self.syntax_keyword),
                    "property": style(self.syntax_property),
                    "punctuation": style(self.syntax_punctuation),
                    "string": style(self.syntax_string),
                    "tag": style(self.syntax_keyword),
                    "text.code.span": style(self.syntax_string),
                    "text.literal": style(self.syntax_string),
                    "title": style(self.syntax_keyword),
                    "type": style(self.syntax_type),
                    "variable": style(self.syntax_variable),
                    "variable.special": style(self.syntax_keyword),
                    "variant": style(self.syntax_type),
                },
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;
    use gpui_kit::component::{ActiveTheme as _, ThemeColor};

    use super::*;
    use crate::views::look::Look;

    /// A colour as the screen has it: between the two forms of one, the last digits differ.
    fn on_screen(color: Hsla) -> String {
        color.to_hex()
    }

    #[gpui::test]
    fn each_palette_gives_the_kit_its_colours(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let ids: Vec<_> = PALETTES.iter().map(|palette| &*palette.id).collect();
        assert_eq!((ids.first(), ids.last(), ids.len()), (Some(&"neutral"), Some(&"gpui"), 11));
        for palette in PALETTES.iter() {
            for mode in [ThemeMode::Dark, ThemeMode::Light] {
                cx.update(|cx| {
                    show(palette, cx);
                    Theme::change(mode, None, cx);
                    let Some(tokens) = palette.tokens(mode.is_dark()) else { return };
                    let (theme, look) = (cx.theme(), Look::of(cx));
                    let keyword = theme.highlight_theme.style("keyword").unwrap().color.unwrap();
                    for (shown, expected) in [
                        (theme.background, tokens.background),
                        (theme.border, tokens.border),
                        (theme.accent, tokens.accent),
                        (theme.danger, tokens.destructive),
                        (theme.sidebar, tokens.sidebar),
                        (keyword, tokens.syntax_keyword),
                        (look.accent, tokens.brand),
                        (look.side, tokens.surface_side),
                    ] {
                        assert_eq!(on_screen(shown), on_screen(expected), "{} {mode:?}", palette.id);
                    }
                });
            }
        }
    }

    #[gpui::test]
    fn gpui_is_the_kit_as_it_comes(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(|cx| {
            let own = [ThemeColor::light(), ThemeColor::dark()];
            for (mode, own) in [ThemeMode::Light, ThemeMode::Dark].into_iter().zip(own) {
                Theme::change(mode, None, cx);
                let code = cx.theme().highlight_theme.clone();
                show(named("volt"), cx);
                Theme::change(mode, None, cx);
                assert!(cx.theme().highlight_theme != code && cx.theme().colors != *own);
                show(named("gpui"), cx);
                Theme::change(mode, None, cx);
                assert!(cx.theme().highlight_theme == code && cx.theme().colors == *own);
                assert!(shown(cx).is_none());
            }
        });
    }

    #[test]
    fn one_that_is_gone_gives_way_to_the_default() {
        assert_eq!(named("dusk").id, "dusk");
        assert_eq!(named("galaxy").id, "neutral");
    }
}
