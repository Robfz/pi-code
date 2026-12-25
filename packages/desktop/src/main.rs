//! Desktop client for a running Pi Code server.
//!
//!   pi-code-desktop [--url http://localhost:4180] [--agent <id>] [--data-dir <folder>]
//!
//! The data folder holds what this client remembers: unsent drafts, the window's place and the open
//! conversation.

extern crate gpui_kit as gpui;

mod ansi;
mod app;
mod attachments;
mod conversation;
mod data_dir;
mod drafts;
mod format;
mod macos;
mod notifications;
mod notifier;
mod overview;
mod place;
mod rows;
mod session_actions;
mod slash;
mod store;
mod views;

use std::path::PathBuf;

use gpui_kit::TaskExt as _;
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
            cx.set_global(data_dir::DataDir(folder));
        }
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        app::open(Api::new(&url), agent, cx).detach_and_log_err(cx);
        cx.activate(true);
    });
}
