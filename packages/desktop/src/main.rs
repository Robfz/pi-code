//! Desktop client for a running Pi Code server.
//!
//!   pi-code-desktop [--url http://localhost:4180] [--agent <id>] [--data-dir <folder>]
//!
//! The data folder holds what this client remembers: unsent drafts, the window's place and the open
//! conversation. With one given, the log goes there too.

extern crate gpui_kit as gpui;

mod ansi;
mod app;
mod attachments;
#[allow(dead_code, reason = "the help and the palette have yet to list them")]
mod commands;
mod conversation;
mod data_dir;
mod drafts;
mod format;
#[allow(dead_code, reason = "views/keyboard.rs has yet to use it")]
mod keymap;
mod macos;
mod notifications;
mod notifier;
mod place;
mod review;
mod rows;
mod session_actions;
mod slash;
mod store;
mod tools;
mod tree;
mod views;
mod visible;
mod web_url;

use std::path::PathBuf;

use pi_code_client::api::Api;
use pi_code_client::log;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let option = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let url = option("--url").unwrap_or_else(|| "http://localhost:4180".into());
    let agent = option("--agent");
    let data_dir = option("--data-dir").map(PathBuf::from);
    let in_library = |folder: &str| std::env::home_dir().map(|home| home.join("Library").join(folder));
    let logs = data_dir.as_ref().map(|folder| folder.join("logs")).or_else(|| in_library("Logs/Pi Code"));
    let data_dir = data_dir.or_else(|| in_library("Application Support/Pi Code"));
    if let Some(folder) = logs {
        log::init(folder);
    }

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
        let opening = app::open(Api::new(&url), agent, cx);
        cx.spawn(async move |_| {
            if let Err(error) = opening.await {
                log::error(format_args!("window: {error:#}"));
            }
        })
        .detach();
        cx.activate(true);
    });
}
