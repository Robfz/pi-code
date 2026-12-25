//! The live turn's last line: what the agent is doing and for how long. Then the run's error.

use gpui_kit::component::alert::Alert;
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex};
use gpui_kit::*;
use pi_code_client::live::{LiveState, StreamingBlock};
use pi_code_client::protocol::{EntryBody, Message};
use pi_code_client::session::Session;

use super::clock::{countdown, elapsed, next_second, now_ms, seconds_left};
use crate::store::Store;

pub struct LiveStatus {
    store: Entity<Store>,
    tick: Option<Task<()>>,
}

impl LiveStatus {
    pub fn new(store: Entity<Store>, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        Self { store, tick: None }
    }
}

/// None unless a run is active or a compaction or retry is pending.
fn activity(live: &LiveState) -> Option<String> {
    let run = &live.run;
    if run.compaction.is_some() {
        return Some("Compacting context".into());
    }
    if let Some(retry) = &run.retry {
        return Some(format!("Retrying {}/{} · {}", retry.attempt, retry.max_attempts, retry.error_message));
    }
    let mut blocks = live.streaming.iter().flat_map(|message| message.blocks.values());
    let thinking = blocks.any(|block| matches!(block, StreamingBlock::Thinking { done: false, .. }));
    run.active.then(|| if thinking { "Thinking" } else { "Working" }.into())
}

/// The error of a run that failed outside an assistant message (whose own error is in its row).
fn run_error(session: &Session) -> Option<SharedString> {
    let run = &session.live.run;
    let error = run.last_error.as_ref().filter(|_| !run.active)?;
    let last_answer = session.active_branch().into_iter().rev().find_map(|entry| match &entry.body {
        EntryBody::Message { message: Message::Assistant(message) } => Some(message),
        _ => None,
    });
    let shown = last_answer.is_some_and(|message| message.error_message.as_ref() == Some(error));
    (!shown).then(|| error.clone().into())
}

/// Three dots lit in turn, one a second since `at`: a continuous animation would redraw the window
/// at the display's rate for as long as the agent works. The view showing them ticks (`next_second`).
pub fn working_dots(at: f64, cx: &App) -> impl IntoElement + use<> {
    let second = ((now_ms() - at) / 1000.).max(0.) as u64;
    let color = cx.theme().info;
    h_flex().flex_none().gap_0p5().children((0..3).map(|dot| {
        let opacity = if second % 3 == dot { 1. } else { 0.4 };
        div().size_1().rounded_full().bg(color.opacity(opacity))
    }))
}

impl Render for LiveStatus {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = self.store.clone();
        let Some(session) = store.read(cx).session() else {
            self.tick = None;
            return div();
        };
        let run = &session.live.run;
        let activity = activity(&session.live).map(SharedString::from);
        let started_at = run.started_at;
        let retry_at = run.retry.as_ref().map(|retry| retry.started_at + retry.delay_ms);
        let error = run_error(session);

        let since = started_at.unwrap_or(0.);
        self.tick = activity.is_some().then(|| next_second(since, cx));
        let muted = cx.theme().muted_foreground;
        let line = activity.map(|activity| {
            h_flex()
                .id("live-status")
                .role(Role::Status)
                .aria_label(activity.clone())
                .test_support()
                .pb_2()
                .gap_3()
                .text_sm()
                .text_color(muted)
                .child(working_dots(since, cx))
                .child(div().min_w_0().truncate().child(activity))
                .children(retry_at.filter(|at| seconds_left(*at) > 0).map(|at| countdown(at, cx)))
                .children(started_at.map(|at| div().flex_none().ml_auto().text_xs().child(elapsed(at))))
        });
        let error = error.map(|error| {
            let icon = Icon::new(gpui_kit::assets::IconName::CircleAlert);
            div().id("run-error").test_support().pb_2().child(Alert::error("alert", error).icon(icon))
        });
        div().children(line).children(error)
    }
}
