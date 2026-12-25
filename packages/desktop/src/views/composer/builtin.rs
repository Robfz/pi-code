//! The slash commands this client runs itself: a port of
//! `packages/web/src/features/conversation/use-builtin-commands.ts`.

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::{App, ClipboardItem, Context, Window};
use pi_code_client::api::Pending;

use super::Composer;
use crate::slash::Builtin;
use crate::views::show_error;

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
        let Some(agent) = &self.agent else { return };
        let api = self.store.read(cx).api.clone();
        match (command.name, args) {
            (name, _) if command.tui_only => {
                let note = Notification::info(format!("/{name} isn't available in Pi Code."));
                window.push_notification(note.title("Use the TUI for this"), cx);
            }
            ("new", _) => {
                self.run(api.new_session(agent), window, cx, |cancelled, _, window, cx| match cancelled {
                    true => inform("New session cancelled", window, cx),
                    false => succeed("Started a new session", window, cx),
                })
            }
            ("clone", _) => {
                self.run(api.clone_session(agent), window, cx, |cancelled, _, window, cx| match cancelled {
                    true => inform("Clone cancelled", window, cx),
                    false => succeed("Cloned the session", window, cx),
                })
            }
            ("name", name) if !name.is_empty() => {
                let done = format!("Renamed to “{name}”");
                self.run(api.set_session_name(agent, name), window, cx, |(), _, window, cx| {
                    succeed(done, window, cx);
                });
            }
            ("model", model) if !model.is_empty() => match model.split_once('/') {
                Some((provider, id)) if !provider.is_empty() => {
                    self.run(api.set_model(agent, provider, id), window, cx, |_, _, _, _| {});
                }
                _ => {
                    let (agent, id) = (agent.clone(), model.to_owned());
                    let models = api.available_models(&agent);
                    self.run(models, window, cx, move |models, this, window, cx| {
                        match models.iter().find(|model| model.id == id) {
                            Some(model) => {
                                let request = api.set_model(&agent, &model.provider, &model.id);
                                this.run(request, window, cx, |_, _, _, _| {});
                            }
                            None => show_error(format!("Unknown model: {id}"), window, cx),
                        }
                    });
                }
            },
            ("thinking", level) if !level.is_empty() => {
                if THINKING_LEVELS.contains(&level) {
                    self.run(api.set_thinking_level(agent, level), window, cx, |(), _, _, _| {});
                } else {
                    show_error(format!("Unknown thinking level: {level}"), window, cx);
                }
            }
            ("compact", args) => {
                let request = api.compact(agent, (!args.is_empty()).then_some(args));
                cx.spawn_in(window, async move |_, cx| {
                    let result = request.await;
                    let _ = cx.update(|window, cx| match result {
                        Ok(_) => succeed("Context compacted", window, cx),
                        // pi reports its own failures in the conversation's status.
                        Err(error) if error.code() == Some("pi_error") => {}
                        Err(error) => show_error(error, window, cx),
                    });
                })
                .detach();
            }
            ("copy", _) => self.run(api.last_assistant_text(agent), window, cx, |text, _, window, cx| {
                match text.filter(|text| !text.is_empty()) {
                    Some(text) => {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                        succeed("Copied the last assistant message", window, cx);
                    }
                    None => inform("No assistant message to copy", window, cx),
                }
            }),
            (name, _) => match command.argument_hint {
                Some(hint) => inform(format!("Type it with its argument: /{name} {hint}"), window, cx),
                None => inform(format!("/{name} isn't available in the desktop client yet"), window, cx),
            },
        }
    }

    /// Awaits a command's result; a failure is shown.
    fn run<T: 'static>(
        &self,
        request: Pending<T>,
        window: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(T, &mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            let result = request.await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(value) => done(value, this, window, cx),
                Err(error) => show_error(error, window, cx),
            });
        })
        .detach();
    }
}
