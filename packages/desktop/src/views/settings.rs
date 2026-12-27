//! The dialog with what the user can choose for the app (`preferences.rs`), and what it is connected to.

use std::cell::Cell;

use gpui_kit::component::button::{Toggle, ToggleGroup};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::keyboard::OnlyDialog;
use super::look::{Look, MICRO};
use crate::macos;
use crate::palettes::{PALETTES, Palette};
use crate::preferences::{DIFF_FONT_SIZES, Preferences, ThemeChoice};
use crate::store::Store;
use crate::visible::visible;

const THEMES: [(ThemeChoice, &str); 3] =
    [(ThemeChoice::System, "System"), (ThemeChoice::Light, "Light"), (ThemeChoice::Dark, "Dark")];

struct Settings {
    preferences: Entity<Preferences>,
    server: SharedString,
    /// The version of the server's pi, once it is known, or why it isn't.
    pi: SharedString,
    /// The dialog's first button would have it, with a ring around it.
    focus: FocusHandle,
    _request: Task<()>,
}

/// Opens the settings, or closes them.
pub fn toggle(store: &Entity<Store>, window: &mut Window, cx: &mut App) {
    let focus = Cell::new(true);
    OnlyDialog::toggle(
        window,
        cx,
        |_, cx| cx.new(|cx| Settings::new(store, cx)),
        move |dialog, settings, window, cx| {
            if focus.replace(false) {
                settings.read(cx).focus.clone().focus(window, cx);
            }
            dialog.title("Settings").child(settings.clone())
        },
    );
}

impl Settings {
    fn new(store: &Entity<Store>, cx: &mut Context<Self>) -> Self {
        let store = store.read(cx);
        let server = visible(store.api.base().to_owned());
        let version = store.api.pi_version();
        let preferences = store.preferences.clone();
        cx.observe(&preferences, |_, _, cx| cx.notify()).detach();
        let request = cx.spawn(async move |this, cx| {
            let pi = version.await.map_or("unknown".into(), visible);
            let _ = this.update(cx, |this, cx| {
                this.pi = pi;
                cx.notify();
            });
        });
        Self { preferences, server, pi: "…".into(), focus: cx.focus_handle(), _request: request }
    }

    /// A choice of which one is always on.
    fn choice(
        &self,
        name: &'static str,
        options: impl Iterator<Item = (SharedString, bool)>,
        choose: fn(&mut Preferences, usize, &mut Context<Preferences>),
        cx: &App,
    ) -> ToggleGroup {
        let look = Look::of(cx);
        let toggle = |(label, is_on): (SharedString, bool)| {
            Toggle::new(label.clone())
                .label(label)
                .checked(is_on)
                .h(px(24.))
                .px_2p5()
                .text_size(MICRO)
                .text_color(if is_on { look.foreground } else { look.muted })
                .when(is_on, |toggle| toggle.bg(look.raised).shadow_xs())
        };
        let preferences = self.preferences.clone();
        ToggleGroup::new(name)
            .single()
            .small()
            .accessibility_label(name)
            .flex_none()
            .gap_0p5()
            .p_0p5()
            .rounded(cx.theme().radius)
            .bg(look.chip)
            .children(options.map(toggle))
            // None is checked after a click on the one that is on.
            .on_click(move |checked: &Vec<bool>, _, cx| {
                if let Some(ix) = checked.iter().position(|checked| *checked) {
                    preferences.update(cx, |preferences, cx| choose(preferences, ix, cx));
                }
            })
    }

    fn theme(&self, cx: &App) -> ToggleGroup {
        let current = self.preferences.read(cx).theme();
        let options = THEMES.into_iter().map(|(theme, name)| (name.into(), theme == current));
        self.choice("Theme", options, |preferences, ix, cx| preferences.set_theme(THEMES[ix].0, cx), cx)
    }

    /// Each with its page and the colours that tell it from the others, in the theme that is shown.
    fn palettes(&self, cx: &App) -> impl IntoElement {
        let look = Look::of(cx);
        let is_dark = cx.theme().is_dark();
        let current = &self.preferences.read(cx).palette().id;
        let toggle = |palette: &'static Palette| {
            let is_on = palette.id == *current;
            let (page, colors) = Look::swatch(palette, is_dark);
            let dots = colors.map(|color| div().size(px(6.)).rounded_full().bg(color));
            let swatch = h_flex().gap_0p5().p_1().rounded_full().border_1().border_color(look.hairline);
            Toggle::new(&*palette.id)
                .child(swatch.bg(page).children(dots))
                .label(&*palette.label)
                .checked(is_on)
                .h(px(28.))
                .gap_1p5()
                .pl_1p5()
                .pr_2p5()
                .text_size(MICRO)
                .text_color(if is_on { look.foreground } else { look.muted })
                .when(is_on, |toggle| toggle.bg(look.chip))
        };
        let preferences = self.preferences.clone();
        ToggleGroup::new("Palette")
            .single()
            .small()
            .accessibility_label("Palette")
            .w_full()
            .flex_wrap()
            .gap_1()
            .children(PALETTES.iter().map(toggle))
            // None is checked after a click on the one that is on.
            .on_click(move |checked: &Vec<bool>, _, cx| {
                if let Some(ix) = checked.iter().position(|checked| *checked) {
                    preferences.update(cx, |preferences, cx| preferences.set_palette(&PALETTES[ix], cx));
                }
            })
    }

    fn diff_font_size(&self, cx: &App) -> ToggleGroup {
        let current = self.preferences.read(cx).diff_font_size();
        let options =
            DIFF_FONT_SIZES.into_iter().map(|size| (format!("{size}px").into(), px(size as f32) == current));
        let choose = |preferences: &mut Preferences, ix: usize, cx: &mut Context<Preferences>| {
            preferences.set_diff_font_size(DIFF_FONT_SIZES[ix], cx);
        };
        self.choice("Diff text size", options, choose, cx)
    }

    fn notifications(&self, cx: &App) -> Switch {
        let preferences = self.preferences.clone();
        let can_notify = macos::can_notify();
        Switch::new("notifications")
            .small()
            .accessibility_label("Notifications")
            .checked(can_notify && preferences.read(cx).notifications())
            .disabled(!can_notify)
            .on_change(move |checked: &bool, _, cx| {
                preferences.update(cx, |preferences, cx| preferences.set_notifications(*checked, cx));
            })
    }
}

/// A setting: its name with what it does under it, and its control.
fn setting(
    name: &'static str,
    hint: &'static str,
    control: impl IntoElement,
    muted: Hsla,
) -> impl IntoElement {
    let texts = v_flex()
        .flex_1()
        .min_w_0()
        .gap_0p5()
        .child(div().font_weight(FontWeight::MEDIUM).child(name))
        .child(div().text_xs().text_color(muted).child(hint));
    h_flex().justify_between().gap_4().child(texts).child(control)
}

/// Something about the app, by its name.
fn fact(name: &'static str, value: SharedString, muted: Hsla) -> impl IntoElement {
    h_flex()
        .id(name)
        .role(Role::Label)
        .aria_label(format!("{name}: {value}"))
        .test_support()
        .gap_4()
        .child(div().w(px(72.)).flex_none().text_color(muted).child(name))
        .child(div().flex_1().min_w_0().truncate().child(value))
}

impl Render for Settings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (muted, border) = (cx.theme().muted_foreground, cx.theme().border);
        let notifications = if macos::can_notify() {
            "When a run finishes, fails or needs input. macOS has to allow them too, in System Settings."
        } else {
            "Only Pi Code.app can send them. This is the plain binary."
        };
        let about = v_flex()
            .gap_1()
            .pt_4()
            .border_t_1()
            .border_color(border)
            .text_xs()
            .child(fact("Pi Code", env!("CARGO_PKG_VERSION").into(), muted))
            .child(fact("Server", self.server.clone(), muted))
            .child(fact("pi", self.pi.clone(), muted));
        v_flex()
            .track_focus(&self.focus)
            .gap_4()
            .text_sm()
            .child(setting("Theme", "System follows macOS.", self.theme(cx), muted))
            .child(
                v_flex()
                    .gap_2()
                    .child(div().font_weight(FontWeight::MEDIUM).child("Palette"))
                    .child(self.palettes(cx)),
            )
            .child(setting("Diff text size", "In diffs and files.", self.diff_font_size(cx), muted))
            .child(setting("Notifications", notifications, self.notifications(cx), muted))
            .child(about)
    }
}
