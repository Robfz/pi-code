//! Desktop client for a running Pi Code server.
//!
//!   pi-code-desktop [--url http://localhost:4180] [--agent <id>] [--data-dir <folder>]
//!
//! The data folder holds what this client remembers, such as unsent drafts.

extern crate gpui_kit as gpui;

mod ansi;
mod app;
mod attachments;
mod conversation;
mod drafts;
mod format;
mod macos;
mod notifications;
mod notifier;
mod overview;
mod rows;
mod session_actions;
mod slash;
mod store;
mod views;

use std::path::PathBuf;

use gpui_kit::component::Theme;
use gpui_kit::*;
use pi_code_client::api::Api;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let option = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let url = option("--url").unwrap_or_else(|| "http://localhost:4180".into());
    let agent = option("--agent");
    let data_dir = option("--data-dir")
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|home| home.join("Library/Application Support/Pi Code")));

    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| {
        app::init(cx);
        if let Some(folder) = data_dir {
            cx.set_global(drafts::DataDir(folder));
        }
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1200.), px(900.)), cx);
        let options =
            WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
        gpui_kit::open_window(options, cx, move |window, cx| {
            Theme::sync_system_appearance(Some(window), cx);
            window
                .observe_window_appearance(|window, cx| Theme::sync_system_appearance(Some(window), cx))
                .detach();
            window.set_window_title("Pi Code");
            cx.new(|cx| app::PiCode::new(Api::new(&url), agent, window, cx))
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
