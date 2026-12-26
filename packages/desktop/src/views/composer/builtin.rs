//! The slash commands this client runs itself: a port of
//! `packages/web/src/features/conversation/use-builtin-commands.ts`.

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::{App, ClipboardItem, Context, Window};
use pi_code_client::api::Pending;

use super::Composer;
use crate::commands::{self, Command};
use crate::review::Tab;
use crate::slash::Builtin;
use crate::views::{session_dialogs, show_error};

const THINKING_LEVELS: [&str; 6] = ["off", "minimal", "low", "medium", "high", "xhigh"];

fn succeed(message: impl Into<gpui_kit::SharedString>, window: &mut Window, cx: &mut App) {
    window.push_notification(Notification::success(message), cx);
}

fn inform(message: impl Into<gpui_kit::SharedString>, window: &mut Window, cx: &mut App) {
    window.push_notification(Notification::info(message), cx);
}

impl Composer {
    pub(super) fn run_builtin(
        &mut self,
        command: &Builtin,
        args: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(actions) = self.actions() else { return };
        let api = self.store.read(cx).api.clone();
        let agent = actions.agent_id.as_str();
        match (command.name, args) {
            (name, _) if command.tui_only => {
                let note = Notification::info(format!("/{name} isn't available in Pi Code."));
                window.push_notification(note.title("Use the TUI for this"), cx);
            }
            ("new", _) => actions.new_session(window, cx).detach(),
            ("resume", _) => commands::run(Command::SearchOrJump, window, cx),
            ("clone", _) => actions.clone_session(window, cx).detach(),
            ("fork", _) => session_dialogs::open_fork(&self.store, window, cx),
            ("session", _) => session_dialogs::open_stats(&self.store, window, cx),
            ("name", "") => session_dialogs::open_rename(&self.store, window, cx),
            ("name", name) => {
                let renamed = actions.rename(name, window, cx);
                let done = format!("Renamed to “{name}”");
                cx.spawn_in(window, async move |_, cx| {
                    if renamed.await {
                        let _ = cx.update(|window, cx| succeed(done, window, cx));
                    }
                })
                .detach();
            }
            // The levels are in the model's popover.
            ("model" | "thinking", "") => {
                self.model_picker.update(cx, |picker, cx| picker.open(window, cx));
            }
            ("model", model) => match model.split_once('/') {
                Some((provider, id)) if !provider.is_empty() => {
                    actions.set_model(provider, id, window, cx).detach();
                }
                _ => {
                    let id = model.to_owned();
                    self.run(api.available_models(agent), window, cx, move |models, window, cx| match models
                        .iter()
                        .find(|model| model.id == id)
                    {
                        Some(model) => {
                            actions.set_model(&model.provider, &model.id, window, cx).detach();
                        }
                        None => show_error(format!("Unknown model: {id}"), window, cx),
                    });
                }
            },
            ("thinking", level) => {
                if THINKING_LEVELS.contains(&level) {
                    actions.set_thinking_level(level, window, cx).detach();
                } else {
                    show_error(format!("Unknown thinking level: {level}"), window, cx);
                }
            }
            ("compact", instructions) => actions.compact(instructions, window, cx).detach(),
            ("copy", _) => {
                self.run(api.last_assistant_text(agent), window, cx, |text, window, cx| {
                    match text.filter(|text| !text.is_empty()) {
                        Some(text) => {
                            cx.write_to_clipboard(ClipboardItem::new_string(text));
                            succeed("Copied the last assistant message", window, cx);
                        }
                        None => inform("No assistant message to copy", window, cx),
                    }
                })
            }
            ("diff", _) => {
                let store = self.store.read(cx);
                let (review, in_repository) = (store.review.clone(), store.in_repository());
                let prs = store.open_prs().to_vec();
                review.update(cx, |review, cx| {
                    review.toggle_tab(agent, Tab::Changes, &prs, in_repository, cx);
                });
            }
            ("tree", _) => self.store.update(cx, |store, cx| store.open_tab(Tab::Tree, cx)),
            (name, _) => inform(format!("/{name} isn't available in the desktop client yet"), window, cx),
        }
    }

    /// Awaits a command's result; a failure is shown.
    fn run<T: 'static>(
        &self,
        request: Pending<T>,
        window: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(T, &mut Window, &mut App) + 'static,
    ) {
        cx.spawn_in(window, async move |_, cx| {
            let result = request.await;
            let _ = cx.update(|window, cx| match result {
                Ok(value) => done(value, window, cx),
                Err(error) => show_error(error, window, cx),
            });
        })
        .detach();
    }
}
