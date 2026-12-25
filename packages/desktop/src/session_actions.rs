//! What can be done to a conversation's session, shared by the header's menu, its dialogs, the model
//! picker and the composer's slash commands. New state and transcripts arrive as stream events. Each action resolves to whether
//! it took effect; a failure shows as a notification.

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::*;
use pi_code_client::api::{Api, Pending};

use crate::store::Store;
use crate::views::show_error;

#[derive(Clone)]
pub struct SessionActions {
    pub store: Entity<Store>,
    pub agent_id: String,
}

/// Awaits `request`, then runs `done` with its result, or shows why it failed.
fn attempt<T: 'static>(
    request: Pending<T>,
    window: &Window,
    cx: &App,
    done: impl FnOnce(T, &mut Window, &mut App) -> bool + 'static,
) -> Task<bool> {
    window.spawn(cx, async move |cx| {
        let result = request.await;
        cx.update(|window, cx| match result {
            Ok(value) => done(value, window, cx),
            Err(error) => {
                show_error(error, window, cx);
                false
            }
        })
        .unwrap_or(false)
    })
}

impl SessionActions {
    pub fn api<'a>(&self, cx: &'a App) -> &'a Api {
        &self.store.read(cx).api
    }

    pub fn set_model(&self, provider: &str, model: &str, window: &Window, cx: &App) -> Task<bool> {
        attempt(self.api(cx).set_model(&self.agent_id, provider, model), window, cx, |_, _, _| true)
    }

    pub fn set_thinking_level(&self, level: &str, window: &Window, cx: &App) -> Task<bool> {
        attempt(self.api(cx).set_thinking_level(&self.agent_id, level), window, cx, |(), _, _| true)
    }

    pub fn rename(&self, name: &str, window: &Window, cx: &App) -> Task<bool> {
        attempt(self.api(cx).set_session_name(&self.agent_id, name), window, cx, |(), _, _| true)
    }

    /// Resolves once the compaction is done.
    pub fn compact(&self, instructions: &str, window: &Window, cx: &App) -> Task<bool> {
        let instructions = Some(instructions.trim()).filter(|text| !text.is_empty());
        let request = self.api(cx).compact(&self.agent_id, instructions);
        window.spawn(cx, async move |cx| {
            let result = request.await;
            let done = result.is_ok();
            let _ = cx.update(|window, cx| match result {
                Ok(_) => window.push_notification(Notification::success("Context compacted"), cx),
                // The run's error already says why pi couldn't.
                Err(error) if error.code() == Some("pi_error") => {}
                Err(error) => show_error(error, window, cx),
            });
            done
        })
    }

    /// Moves the conversation to a new session that ends before the user message `entry`, whose
    /// text goes to the composer.
    pub fn fork(&self, entry: &str, window: &Window, cx: &App) -> Task<bool> {
        let request = self.api(cx).fork(&self.agent_id, entry);
        let Self { store, agent_id } = self.clone();
        attempt(request, window, cx, move |fork, window, cx| {
            if fork.cancelled {
                window.push_notification(Notification::info("Fork cancelled"), cx);
                return false;
            }
            store.update(cx, |store, cx| {
                store.drafts.update(cx, |drafts, cx| drafts.replace(&agent_id, fork.text, cx));
                store.select(agent_id, cx);
            });
            window.push_notification(Notification::success("Forked into a new session"), cx);
            true
        })
    }

    /// Moves the conversation to a new, empty session.
    pub fn new_session(&self, window: &Window, cx: &App) -> Task<bool> {
        attempt(self.api(cx).new_session(&self.agent_id), window, cx, |cancelled, window, cx| {
            let note = if cancelled {
                Notification::info("New session cancelled")
            } else {
                Notification::success("Started a new session")
            };
            window.push_notification(note, cx);
            !cancelled
        })
    }

    /// Moves the conversation to a copy of its session.
    pub fn clone_session(&self, window: &Window, cx: &App) -> Task<bool> {
        attempt(self.api(cx).clone_session(&self.agent_id), window, cx, |cancelled, window, cx| {
            let note = if cancelled {
                Notification::info("Clone cancelled")
            } else {
                Notification::success("Cloned the session")
            };
            window.push_notification(note, cx);
            !cancelled
        })
    }

    /// Starts a conversation in the folder `cwd` and shows it.
    pub fn start_conversation(&self, cwd: &str, window: &Window, cx: &App) -> Task<bool> {
        let request = self.api(cx).open_agent(cwd);
        let store = self.store.clone();
        attempt(request, window, cx, move |agent, _, cx| {
            store.update(cx, |store, cx| store.select(agent.id, cx));
            true
        })
    }

    /// Restarts pi, which has exited.
    pub fn restart(&self, window: &Window, cx: &App) -> Task<bool> {
        attempt(self.api(cx).restart_agent(&self.agent_id), window, cx, |_, _, _| true)
    }

    /// Stops pi and closes the conversation. Its session stays in the catalog.
    pub fn close(&self, window: &Window, cx: &App) -> Task<bool> {
        attempt(self.api(cx).close_agent(&self.agent_id), window, cx, |(), _, _| true)
    }

    pub fn stop_run(&self, window: &Window, cx: &App) -> Task<bool> {
        attempt(self.api(cx).abort(&self.agent_id), window, cx, |(), _, _| true)
    }
}
