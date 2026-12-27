//! The dialog of the settings: what opens it, and that each choice shows at once.

use gpui_kit::component::{ActiveTheme as _, Colorize as _, ThemeMode};
use gpui_kit::px;

use super::sessions::{click, has_dialog};
use super::*;
use crate::data_dir::TestDir;
use crate::palettes::{self, PALETTES};
use crate::store::Connection;

fn open_settings(cx: &mut VisualTestContext) {
    press(cx, "cmd-,");
    wait(cx, |cx| shows(cx, "Notifications"));
}

fn theme(cx: &mut VisualTestContext) -> ThemeMode {
    cx.update(|_, cx| cx.theme().mode)
}

#[gpui::test]
fn its_keys_and_its_button_open_it(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let (_, cx) = open_window(&harness, cx);
    cx.update(|window, _| window.activate_window());
    wait(cx, |cx| shows(cx, "Connected"));
    for keys in ["cmd-,", "cmd-k s"] {
        press(cx, keys);
        wait(cx, |cx| shows(cx, "Notifications"));
        press(cx, "escape");
        wait(cx, |cx| !shows(cx, "Notifications"));
    }
    click(cx, "Settings");
    wait(cx, |cx| shows(cx, "Notifications"));
    let server = format!("Server: {}", harness.api.base());
    assert!(shows(cx, &server) && shows(cx, concat!("Pi Code: ", env!("CARGO_PKG_VERSION"))));
    wait(cx, |cx| !shows(cx, "pi: …"));
    // Not a second time over itself.
    press(cx, "cmd-,");
    press(cx, "escape");
    wait(cx, |cx| !shows(cx, "Notifications"));
    assert!(!has_dialog(cx));

    // Nor over another dialog.
    press(cx, "cmd-p");
    assert!(has_dialog(cx));
    press(cx, "cmd-,");
    assert!(!shows(cx, "Notifications"));
}

#[gpui::test]
fn a_theme_shows_at_once_and_the_next_time(cx: &mut TestAppContext) {
    let _folder = TestDir::new("settings-theme", cx);
    let harness = Harness::start(&["chat"]);
    let (_, window) = open_window(&harness, cx);
    window.update(|window, _| window.activate_window());
    assert_eq!(theme(window), ThemeMode::Light);
    open_settings(window);
    click(window, "Dark");
    assert_eq!(theme(window), ThemeMode::Dark);
    // A click on the one that is on leaves it.
    click(window, "Dark");
    assert_eq!(theme(window), ThemeMode::Dark);
    click(window, "System");
    assert_eq!(theme(window), ThemeMode::Light);
    click(window, "Dark");

    let (_, next) = open_window(&harness, cx);
    assert_eq!(theme(next), ThemeMode::Dark);
}

#[gpui::test]
fn a_palette_shows_at_once_in_every_theme_and_the_next_time(cx: &mut TestAppContext) {
    let _folder = TestDir::new("settings-palette", cx);
    let harness = Harness::start(&["chat"]);
    let page = |cx: &mut VisualTestContext| cx.update(|_, cx| cx.theme().background.to_hex());
    let page_of = |id: &str, is_dark| palettes::named(id).tokens(is_dark).unwrap().background.to_hex();
    let (_, window) = open_window(&harness, cx);
    window.update(|window, _| window.activate_window());
    assert_eq!(page(window), page_of("neutral", false));
    open_settings(window);
    for palette in PALETTES.iter() {
        assert!(shows(window, &palette.label), "{}", palette.id);
    }
    click(window, "Dusk");
    assert_eq!(page(window), page_of("dusk", false));
    click(window, "Dark");
    assert_eq!(page(window), page_of("dusk", true));
    // A click on the one that is on leaves it.
    click(window, "Dusk");
    assert_eq!(page(window), page_of("dusk", true));

    let (_, next) = open_window(&harness, cx);
    assert_eq!(page(next), page_of("dusk", true));
}

#[gpui::test]
fn the_size_of_diffs_is_the_one_picked(cx: &mut TestAppContext) {
    let harness = Harness::start(&["chat"]);
    let (store, cx) = open_window(&harness, cx);
    cx.update(|window, _| window.activate_window());
    open_settings(cx);
    click(cx, "16px");
    let size = store.read_with(cx, |store, cx| store.preferences.read(cx).diff_font_size());
    assert_eq!(size, px(16.));
}

#[gpui::test]
fn without_notifications_an_agent_only_counts(cx: &mut TestAppContext) {
    let harness = Harness::start(&["dev/dialogs.jsonl", "dev/dialogs.jsonl"]);
    let [silent, heard] = [0, 1].map(|ix| harness.conversations[ix].id());
    cx.update(|cx| cx.set_app_identity("test", "Test"));
    let (store, cx) = open_window(&harness, cx);
    cx.update(|window, _| window.activate_window());
    run_until(&store, cx, |store| store.connection == Connection::Live);
    let flip = |cx: &mut VisualTestContext| {
        open_settings(cx);
        click(cx, "Notifications");
        press(cx, "escape");
        wait(cx, |cx| !shows(cx, "Notifications"));
    };
    let asks = |id: &str, cx: &mut VisualTestContext| {
        send_prompt(&store, cx, id);
        run_until(&store, cx, |store| store.agents[id].attention == "input");
    };
    flip(cx);
    asks(silent, cx);
    flip(cx);
    asks(heard, cx);
    wait(cx, |cx| !cx.delivered_system_notifications().is_empty());
    let delivered = cx.delivered_system_notifications();
    let tags: Vec<_> = delivered.iter().map(|notification| notification.tag.to_string()).collect();
    assert_eq!(tags, [heard]);
}
