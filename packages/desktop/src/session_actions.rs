//! What can be done to a conversation's session, shared by the header's menu, its dialogs and the
//! model picker. New state and transcripts arrive as stream events. Each action resolves to whether
//! it took effect; a failure shows as a notification.

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::*;
use pi_code_client::api::{Api, Pending};

use crate::store::Store;

/// Emitted by the store when the composer's draft in the agent's conversation is to be replaced.
#[cfg_attr(not(test), expect(dead_code, reason = "the composer subscribes to it"))]
pub struct ReplaceDraft {
    pub agent_id: String,
    pub text: String,
}

impl EventEmitter<ReplaceDraft> for Store {}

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
                window.push_notification(Notification::error(error.to_string()), cx);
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
            let note = match &result {
                Ok(_) => Notification::success("Context compacted"),
                // The run's error already says why pi couldn't.
                Err(error) if error.code() == Some("pi_error") => return false,
                Err(error) => Notification::error(error.to_string()),
            };
            let _ = cx.update(|window, cx| window.push_notification(note, cx));
            result.is_ok()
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
                store.select(agent_id.clone(), cx);
                cx.emit(ReplaceDraft { agent_id, text: fork.text });
            });
            window.push_notification(Notification::success("Forked into a new session"), cx);
            true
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
