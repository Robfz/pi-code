//! What the user chose for the app, whatever the server: the theme, the palette, the size of the text of diffs,
//! and whether agents notify. An entity of its own, reached as `store.preferences`, and written whole at every change.

use std::path::PathBuf;

use gpui_kit::{App, Context, EventEmitter, Pixels, px};
use pi_code_client::log;
use serde::{Deserialize, Serialize};

use crate::data_dir;
use crate::palettes::{self, Palette};

/// The sizes the text of diffs can have, in pixels.
pub const DIFF_FONT_SIZES: [u32; 5] = [11, 12, 13, 14, 16];
const DEFAULT_DIFF_FONT_SIZE: u32 = 13;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    /// As macOS is, light or dark.
    #[default]
    System,
    Light,
    Dark,
}

/// Another theme or palette was chosen.
pub struct ThemeChanged;

/// The text of diffs has another size.
pub struct DiffFontChanged;

impl EventEmitter<ThemeChanged> for Preferences {}
impl EventEmitter<DiffFontChanged> for Preferences {}

/// As they are in the file.
#[derive(Deserialize, Serialize)]
#[serde(default)]
struct Saved {
    theme: ThemeChoice,
    /// Its id.
    palette: String,
    diff_font_size: u32,
    notifications: bool,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::System,
            palette: palettes::PALETTES[0].id.clone(),
            diff_font_size: DEFAULT_DIFF_FONT_SIZE,
            notifications: true,
        }
    }
}

pub struct Preferences {
    saved: Saved,
    file: Option<PathBuf>,
}

impl Preferences {
    pub fn new(cx: &App) -> Self {
        let file = data_dir::app_file("preferences", cx);
        let mut saved: Saved = file.as_deref().map(data_dir::read).unwrap_or_default();
        if !DIFF_FONT_SIZES.contains(&saved.diff_font_size) {
            saved.diff_font_size = DEFAULT_DIFF_FONT_SIZE;
        }
        Self { saved, file }
    }

    pub fn theme(&self) -> ThemeChoice {
        self.saved.theme
    }

    pub fn set_theme(&mut self, theme: ThemeChoice, cx: &mut Context<Self>) {
        self.saved.theme = theme;
        cx.emit(ThemeChanged);
        self.changed(cx);
    }

    pub fn palette(&self) -> &'static Palette {
        palettes::named(&self.saved.palette)
    }

    pub fn set_palette(&mut self, palette: &Palette, cx: &mut Context<Self>) {
        self.saved.palette.clone_from(&palette.id);
        cx.emit(ThemeChanged);
        self.changed(cx);
    }

    /// Whether agents that need attention notify.
    pub fn notifications(&self) -> bool {
        self.saved.notifications
    }

    pub fn set_notifications(&mut self, notifications: bool, cx: &mut Context<Self>) {
        self.saved.notifications = notifications;
        self.changed(cx);
    }

    /// The size of the text of diffs and files.
    pub fn diff_font_size(&self) -> Pixels {
        px(self.saved.diff_font_size as f32)
    }

    /// Takes one of `DIFF_FONT_SIZES`.
    pub fn set_diff_font_size(&mut self, size: u32, cx: &mut Context<Self>) {
        self.saved.diff_font_size = size;
        cx.emit(DiffFontChanged);
        self.changed(cx);
    }

    fn next_diff_font_size(&self, larger: bool) -> Option<u32> {
        let mut sizes = DIFF_FONT_SIZES.into_iter();
        if larger {
            sizes.find(|size| *size > self.saved.diff_font_size)
        } else {
            sizes.rfind(|size| *size < self.saved.diff_font_size)
        }
    }

    /// Whether there is a size to step to.
    pub fn can_step_diff_font(&self, larger: bool) -> bool {
        self.next_diff_font_size(larger).is_some()
    }

    /// Makes the text of diffs a size larger or smaller.
    pub fn step_diff_font(&mut self, larger: bool, cx: &mut Context<Self>) {
        if let Some(size) = self.next_diff_font_size(larger) {
            self.set_diff_font_size(size, cx);
        }
    }

    /// A failure to write is only logged: the next change writes them again.
    fn changed(&self, cx: &mut Context<Self>) {
        cx.notify();
        if let Some(file) = &self.file
            && let Err(error) = data_dir::write(file, &self.saved)
        {
            log::error(format_args!("preferences: {error}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use gpui_kit::{AppContext as _, Entity, TestAppContext};

    use super::*;
    use crate::data_dir::TestDir;

    fn preferences(cx: &mut TestAppContext) -> Entity<Preferences> {
        cx.new(|cx| Preferences::new(cx))
    }

    fn all(preferences: &Entity<Preferences>, cx: &mut TestAppContext) -> (ThemeChoice, Pixels, bool) {
        preferences.read_with(cx, |saved, _| (saved.theme(), saved.diff_font_size(), saved.notifications()))
    }

    #[gpui::test]
    fn each_change_is_kept_with_the_others(cx: &mut TestAppContext) {
        let _folder = TestDir::new("preferences", cx);
        let first = preferences(cx);
        assert_eq!(all(&first, cx), (ThemeChoice::System, px(13.), true));
        first.update(cx, |first, cx| {
            first.set_theme(ThemeChoice::Dark, cx);
            first.set_notifications(false, cx);
            first.set_diff_font_size(16, cx);
        });
        let next = preferences(cx);
        assert_eq!(all(&next, cx), (ThemeChoice::Dark, px(16.), false));
    }

    #[gpui::test]
    fn a_palette_that_is_gone_takes_nothing_else_with_it(cx: &mut TestAppContext) {
        let _folder = TestDir::new("preferences-palette", cx);
        let first = preferences(cx);
        first.update(cx, |first, cx| {
            first.set_theme(ThemeChoice::Dark, cx);
            first.set_palette(palettes::named("gpui"), cx);
        });
        assert_eq!(preferences(cx).read_with(cx, |saved, _| &*saved.palette().id), "gpui");
        let file = cx.update(|cx| data_dir::app_file("preferences", cx)).unwrap();
        fs::write(&file, fs::read_to_string(&file).unwrap().replace("gpui", "gone")).unwrap();
        let read = preferences(cx).read_with(cx, |saved, _| (saved.theme(), &*saved.palette().id));
        assert_eq!(read, (ThemeChoice::Dark, "neutral"));
    }

    #[gpui::test]
    fn the_text_of_diffs_steps_through_its_sizes(cx: &mut TestAppContext) {
        preferences(cx).update(cx, |preferences, cx| {
            for expected in [14., 16., 16.] {
                preferences.step_diff_font(true, cx);
                assert_eq!(preferences.diff_font_size(), px(expected));
            }
            assert!(!preferences.can_step_diff_font(true));
            for _ in 0..5 {
                preferences.step_diff_font(false, cx);
            }
            let size = (preferences.diff_font_size(), preferences.can_step_diff_font(false));
            assert_eq!(size, (px(11.), false));
        });
    }

    #[gpui::test]
    fn what_the_file_lacks_or_has_wrong_is_the_default(cx: &mut TestAppContext) {
        let _folder = TestDir::new("preferences-damaged", cx);
        let file = cx.update(|cx| data_dir::app_file("preferences", cx)).unwrap();
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        for (content, size) in
            [(r#"{ "diff_font_size": 16 }"#, 16.), (r#"{ "diff_font_size": 200 }"#, 13.), ("{nope", 13.)]
        {
            fs::write(&file, content).unwrap();
            let read = preferences(cx);
            assert_eq!(all(&read, cx), (ThemeChoice::System, px(size), true), "{content}");
        }
    }
}
