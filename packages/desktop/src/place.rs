//! Where the user was with a server: the window's place on the screen and the open conversation,
//! written to a file as they change and restored at the next launch.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::{
    App, Bounds, Context, Entity, Pixels, PlatformDisplay, Task, Window, WindowBounds, WindowOptions, px,
    size,
};
use pi_code_client::log;
use serde::{Deserialize, Serialize};

use crate::data_dir;
use crate::store::Store;
use crate::views::title_bar;

/// The window's place is recorded once it kept still for this long: on its way to filling the screen
/// it passes through sizes nobody chose.
const SETTLED: Duration = Duration::from_millis(500);
/// A conversation that was on screen for this long doesn't end the app. What is in it can be anyone's.
const OPENED: Duration = Duration::from_secs(3);
/// A window with less than this on the display, in either direction, opens in the default place.
const REACHABLE: Pixels = px(100.);

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Windowed,
    Maximized,
    Fullscreen,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
struct WindowPlace {
    /// The display's UUID.
    display: String,
    /// From the display's top left corner, with the size of the content. While the window fills the
    /// screen, those it goes back to.
    bounds: Bounds<Pixels>,
    mode: Mode,
}

#[derive(Default, Deserialize, Serialize)]
struct Stored {
    window: Option<WindowPlace>,
    /// The agent's id.
    conversation: Option<String>,
    /// Whether the app may still end by opening it: it is left out of the next launch then.
    #[serde(default)]
    opening: bool,
}

pub struct Place {
    stored: Stored,
    file: Option<PathBuf>,
    settling: Option<Task<()>>,
    opened: Option<Task<()>>,
    /// Whether this launch opened a conversation.
    has_opened: bool,
}

impl Place {
    /// The user's last place with the server at `origin`.
    pub fn read(origin: &str, cx: &App) -> Self {
        let file = data_dir::file("places", origin, cx);
        let mut stored: Stored = file.as_deref().map(data_dir::read).unwrap_or_default();
        if std::mem::take(&mut stored.opening) {
            log::error("place: the app ended as it opened a conversation, and starts without it");
            stored.conversation = None;
        }
        Self { stored, file, settling: None, opened: None, has_opened: false }
    }

    pub fn conversation(&self) -> Option<String> {
        self.stored.conversation.clone()
    }

    /// Options for a window where it was, if that is on a connected display, else in the middle of
    /// the primary one.
    pub fn window_options(&self, cx: &App) -> WindowOptions {
        let restored = self.stored.window.as_ref().and_then(|WindowPlace { display, bounds, mode }| {
            let is_it = |other: &dyn PlatformDisplay| other.uuid().is_ok_and(|id| id.to_string() == *display);
            let display = cx.displays().into_iter().find(|display| is_it(display.as_ref()))?;
            let area = display.visible_bounds();
            let bounds = Bounds::new(bounds.origin, bounds.size.min(&area.size));
            let visible = bounds.intersect(&area).size;
            let bounds = match mode {
                Mode::Windowed => WindowBounds::Windowed(bounds),
                Mode::Maximized => WindowBounds::Maximized(bounds),
                Mode::Fullscreen => WindowBounds::Fullscreen(bounds),
            };
            (visible.width >= REACHABLE && visible.height >= REACHABLE).then(|| (display.id(), bounds))
        });
        let (display_id, bounds) = restored.map(|(id, bounds)| (Some(id), bounds)).unwrap_or_else(|| {
            (None, WindowBounds::Windowed(Bounds::centered(None, size(px(1200.), px(900.)), cx)))
        });
        WindowOptions {
            window_bounds: Some(bounds),
            display_id,
            titlebar: Some(title_bar::options()),
            // Else macOS moves the window from the controls there too, and can delay clicks on them.
            app_owns_titlebar_drag: true,
            ..Default::default()
        }
    }

    /// Records every change of the window's place and of the store's open conversation.
    pub fn follow(self, store: &Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_window_bounds(window, |this, window, cx| {
            this.settling = Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(SETTLED).await;
                let _ = this.update_in(cx, |this, window, cx| this.record_window(window, cx));
            }));
        })
        .detach();
        cx.observe(store, |this, store, cx| {
            let store = store.read(cx);
            let open = store.conversation.as_ref().map(|conversation| &conversation.agent_id);
            let is_other = this.stored.conversation.as_ref() != open;
            if !store.is_restoring() && (is_other || open.is_some() && !this.has_opened) {
                this.stored.conversation = open.cloned();
                this.stored.opening = open.is_some();
                this.has_opened = true;
                this.opened = None;
                this.save();
            }
            if this.stored.opening && this.opened.is_none() && store.session().is_some() {
                this.opened = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(OPENED).await;
                    let _ = this.update(cx, |this, _| this.end_opening());
                }));
            }
        })
        .detach();
        cx.on_app_quit(|this, _| {
            this.end_opening();
            async {}
        })
        .detach();
        cx.on_release(|this, _| this.end_opening()).detach();
        self
    }

    fn end_opening(&mut self) {
        if std::mem::take(&mut self.stored.opening) {
            self.save();
        }
    }

    fn record_window(&mut self, window: &Window, cx: &App) {
        let Some(display) = window.display(cx).and_then(|display| display.uuid().ok()) else { return };
        let mode = match (window.is_fullscreen(), window.is_maximized()) {
            (true, _) => Mode::Fullscreen,
            (false, true) => Mode::Maximized,
            (false, false) => Mode::Windowed,
        };
        let current = window.window_bounds().get_bounds();
        let bounds = match mode {
            // A window is opened with the size of its content.
            Mode::Windowed => Bounds::new(current.origin, window.viewport_size()),
            _ => self.stored.window.as_ref().map_or(current, |place| place.bounds),
        };
        let place = Some(WindowPlace { display: display.to_string(), bounds, mode });
        if self.stored.window != place {
            self.stored.window = place;
            self.save();
        }
    }

    /// A failure is only logged: the next change writes everything again.
    fn save(&self) {
        if let Some(file) = &self.file
            && let Err(error) = data_dir::write(file, &self.stored)
        {
            log::error(format_args!("place: {error}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use gpui_kit::{DisplayId, TestAppContext, point};
    use serde_json::{Value, json};

    use super::*;
    use crate::data_dir::TestDir;

    const ORIGIN: &str = "http://localhost:1";

    /// The bounds a window opens with, and on which display, when the file holds `stored`.
    fn opens_at(stored: &str, cx: &mut TestAppContext) -> (WindowBounds, Option<DisplayId>) {
        cx.update(|cx| {
            let file = data_dir::file("places", ORIGIN, cx).unwrap();
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, stored).unwrap();
            let options = Place::read(ORIGIN, cx).window_options(cx);
            (options.window_bounds.unwrap(), options.display_id)
        })
    }

    fn stored(display: &str, mode: &str, [x, y, width, height]: [f32; 4]) -> Value {
        let bounds = json!({ "origin": { "x": x, "y": y }, "size": { "width": width, "height": height } });
        json!({ "window": { "display": display, "bounds": bounds, "mode": mode }, "conversation": null })
    }

    fn bounds([x, y, width, height]: [f32; 4]) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    #[gpui::test]
    fn a_window_opens_where_it_was_only_on_a_connected_display(cx: &mut TestAppContext) {
        let _folder = TestDir::new("places-bounds", cx);
        let (display, id) = cx.update(|cx| {
            let display = cx.primary_display().unwrap();
            (display.uuid().unwrap().to_string(), display.id())
        });
        // The test display is 1920x1080.
        let place = [100., 50., 900., 700.];
        for (mode, expected) in [
            ("windowed", WindowBounds::Windowed(bounds(place))),
            ("maximized", WindowBounds::Maximized(bounds(place))),
            ("fullscreen", WindowBounds::Fullscreen(bounds(place))),
        ] {
            let opened = opens_at(&stored(&display, mode, place).to_string(), cx);
            assert_eq!(opened, (expected, Some(id)));
        }
        let partly_out = [-500., 900., 900., 700.];
        let opened = opens_at(&stored(&display, "windowed", partly_out).to_string(), cx);
        assert_eq!(opened, (WindowBounds::Windowed(bounds(partly_out)), Some(id)));
        let larger = opens_at(&stored(&display, "windowed", [0., 0., 3000., 700.]).to_string(), cx);
        assert_eq!(larger.0, WindowBounds::Windowed(bounds([0., 0., 1920., 700.])));

        let middle = (WindowBounds::Windowed(bounds([360., 90., 1200., 900.])), None);
        let gone = "00000000-0000-0000-0000-000000000000";
        for stored in [
            stored(gone, "windowed", place),
            stored(&display, "windowed", [1900., 50., 900., 700.]),
            stored(&display, "windowed", [100., 50., 0., -700.]),
            stored(&display, "minimized", place),
            json!({}),
        ] {
            assert_eq!(opens_at(&stored.to_string(), cx), middle, "{stored}");
        }
        assert_eq!(opens_at("{\"window\": {", cx), middle);
    }
}
