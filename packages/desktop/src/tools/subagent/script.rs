//! An ultraspawn run: the script's phases, the agents it called, what it logged and what it returned.

use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::subagents::{AgentStatus, Phase, ScriptAgent, ScriptStatus, Ultraspawn};

use super::{APART, BadgeTone, NEAR, Parts, TextTone};
use super::{badge, cost, failure, muted, named, small, status_icon, status_name, strong};
use crate::format;
use crate::tools::{Body, ToolCall, plural, truncate};
use crate::views::StepLine;
use crate::views::clock::elapsed;
use crate::views::look::{LEAD, Look};

/// The agents and the latest log lines shown before the rest is asked for.
const VISIBLE_AGENTS: usize = 8;
const VISIBLE_LOGS: usize = 5;

/// The parts that open what is left out.
const MORE_AGENTS: &str = "more-agents";
const EARLIER_LOGS: &str = "earlier-logs";

fn count(agents: &[ScriptAgent], status: AgentStatus) -> usize {
    agents.iter().filter(|agent| agent.status == status).count()
}

/// "3/5 done · 1 failed · $0.0123".
pub fn progress(script: &Ultraspawn) -> Option<String> {
    let (total, failed) = (script.agents.len(), count(&script.agents, AgentStatus::Failed));
    let words = [
        (total > 0).then(|| format!("{}/{total} done", count(&script.agents, AgentStatus::Done))),
        (failed > 0).then(|| format!("{failed} failed")),
        (script.cost > 0.).then(|| cost(script.cost)),
    ];
    Some(words.into_iter().flatten().collect::<Vec<_>>().join(" · ")).filter(|progress| !progress.is_empty())
}

pub fn push_parts(script: &Ultraspawn, call: &ToolCall, is_open: &dyn Fn(&str) -> bool, parts: &mut Parts) {
    let is_live = call.status.is_active() && script.status == ScriptStatus::Running;
    // The details of a run that was interrupted say that its agents still run.
    let agents = script.agents.iter().cloned().map(|agent| match agent.status {
        AgentStatus::Running if !is_live => {
            ScriptAgent { status: AgentStatus::Failed, reason: Some("interrupted".into()), ..agent }
        }
        _ => agent,
    });
    let agents: Vec<ScriptAgent> = agents.collect();

    push_header(script, &agents, is_live, parts);
    let error = script.error.as_deref().filter(|error| !error.is_empty());
    if let Some(error) = error.filter(|_| script.status != ScriptStatus::Done && call.result.is_none()) {
        parts.push_text("error", error.to_owned(), APART, TextTone::Error);
    }
    for (ix, phase) in script.phases.iter().enumerate() {
        push_phase(ix, phase, &agents, is_live, parts);
    }
    push_agents(agents, is_live, is_open(MORE_AGENTS), parts);
    push_logs(&script.logs, is_open(EARLIER_LOGS), parts);
    if call.result.is_some() {
        parts.push_result(call);
    }
}

/// The run's name, how it does, its agents by status, its cost and its time.
fn push_header(script: &Ultraspawn, agents: &[ScriptAgent], is_live: bool, parts: &mut Parts) {
    let mut words = vec![script.status.name().to_owned()];
    // A run refused before it started has no numbers.
    if script.status != ScriptStatus::Canceled {
        let queued = count(agents, AgentStatus::Queued);
        words.extend([
            format!("{} done", count(agents, AgentStatus::Done)),
            format!("{} failed", count(agents, AgentStatus::Failed)),
            format!("{} running", count(agents, AgentStatus::Running)),
        ]);
        words.extend((queued > 0).then(|| format!("{queued} queued")));
        words.extend([format!("{} spawned", script.spawned), cost(script.cost)]);
        words.extend(script.time.duration_ms().map(format::duration));
    }
    let (name, words) = (script.name.clone(), words.join(" · "));
    let since = script.time.started_at.filter(|_| is_live && script.time.ended_at.is_none());
    parts.push_ticking("run", words.clone(), since.is_some(), move |body, _, cx| {
        let look = Look::of(cx);
        let time = since.map(|since| format!(" · {}", elapsed(since))).unwrap_or_default();
        let text = SharedString::from(format!("{name} · {words}{time}"));
        let strong = HighlightStyle {
            color: Some(look.foreground),
            font_weight: Some(FontWeight::MEDIUM),
            ..Default::default()
        };
        let styled = StyledText::new(text.clone()).with_highlights([(0..name.len(), strong)]);
        named(muted(small(div()), cx).child(styled), body, vec![text.to_string()]).into_any_element()
    });
}

/// A phase, with how many of its agents are done.
fn push_phase(ix: usize, phase: &Phase, agents: &[ScriptAgent], is_live: bool, parts: &mut Parts) {
    let of_phase = agents.iter().filter(|agent| agent.phase_ix == Some(ix));
    let failed = of_phase.clone().filter(|agent| agent.status == AgentStatus::Failed).count();
    let done = of_phase.clone().filter(|agent| agent.status == AgentStatus::Done).count();
    let count = format!("{}/{}", done + failed, of_phase.count());
    let is_running = phase.is_running && is_live;
    let status = if is_running { AgentStatus::Running } else { AgentStatus::Done };
    let failed = (failed > 0).then(|| format!("{failed} failed"));
    let duration = phase.time.duration_ms().map(format::duration);
    let name = phase.name.clone();
    parts.push_ticking(format!("phase-{ix}"), (), is_running, move |body, _, cx| {
        let words =
            [Some(status_name(status)), Some(&*name), Some(&*count), failed.as_deref(), duration.as_deref()];
        let words = words.into_iter().flatten().map(str::to_owned).collect();
        let line = small(h_flex())
            .gap_1p5()
            .child(status_icon(status, body, cx))
            .child(strong(name.clone()).flex_shrink(1.).min_w_0().truncate())
            .child(muted(div().flex_none(), cx).child(count.clone()))
            .children(
                failed
                    .clone()
                    .map(|failed| div().flex_none().text_color(Look::of(cx).error_text).child(failed)),
            )
            .child(div().flex_1())
            .children(duration.clone().map(|duration| muted(div().flex_none(), cx).child(duration)));
        div().pt(if ix == 0 { APART } else { NEAR }).child(named(line, body, words)).into_any_element()
    });
}

/// The agents, those that run first and then those that failed. The first few are shown, and the
/// others once they are asked for.
fn push_agents(agents: Vec<ScriptAgent>, is_live: bool, shows_all: bool, parts: &mut Parts) {
    let mut agents: Vec<(usize, ScriptAgent)> = agents.into_iter().enumerate().collect();
    agents.sort_by_key(|(_, agent)| match agent.status {
        AgentStatus::Running => 0,
        AgentStatus::Failed => 1,
        AgentStatus::Done | AgentStatus::Queued => 2,
    });
    let hidden = agents.len().saturating_sub(VISIBLE_AGENTS);
    let mut place = 0;
    let mut push = |(ix, agent): (usize, ScriptAgent), parts: &mut Parts| {
        push_agent(ix, agent, is_live, place == 0, parts);
        place += 1;
    };
    let mut agents = agents.into_iter();
    for agent in agents.by_ref().take(VISIBLE_AGENTS) {
        push(agent, parts);
    }
    if hidden > 0 {
        push_toggle(MORE_AGENTS, plural(hidden, "more agent", "more agents"), NEAR, shows_all, parts);
    }
    if shows_all {
        for agent in agents {
            push(agent, parts);
        }
    }
}

fn push_agent(ix: usize, agent: ScriptAgent, is_live: bool, is_first: bool, parts: &mut Parts) {
    let failed = agent.status == AgentStatus::Failed;
    let error = agent.error.as_deref().and_then(|error| error.split('\n').next());
    let why: Vec<&str> =
        [agent.reason.as_deref(), error].into_iter().flatten().filter(|w| !w.is_empty()).collect();
    let why = Some(why.join(": ")).filter(|why| failed && !why.is_empty());
    let why = why.map(|why| SharedString::from(truncate(&why, 200)));
    let is_running = agent.status == AgentStatus::Running;
    let version = (is_first, why.clone());
    parts.push_ticking(format!("agent-{ix}"), version, is_running, move |body, _, cx| {
        let failure = why.as_ref().map(|why| failure(body.id("failure"), why, cx).pl(LEAD));
        div()
            .pt(if is_first { APART } else { NEAR })
            .child(agent_line(&agent, is_live, body, cx))
            .children(failure)
            .into_any_element()
    });
}

fn agent_line(agent: &ScriptAgent, is_live: bool, body: &Body, cx: &App) -> impl IntoElement + use<> {
    let since = agent.time.started_at.filter(|_| is_live && agent.status == AgentStatus::Running);
    let duration = agent.time.duration_ms().map(|ms| format::duration(ms).into());
    let duration: Option<SharedString> = duration.or_else(|| since.map(elapsed));
    let attempts = (agent.attempts > 1).then(|| format!("{}×", agent.attempts));
    let spent = (agent.cost > 0.).then(|| cost(agent.cost));
    let isolated = agent.is_isolated.then_some("isolated");
    let words = [
        Some(status_name(agent.status)),
        Some(&*agent.name),
        agent.label.as_deref(),
        agent.phase.as_deref(),
        isolated,
        attempts.as_deref(),
        spent.as_deref(),
        duration.as_deref(),
    ];
    let words = words.into_iter().flatten().map(str::to_owned).collect();
    let outline = |text: &str| badge(text.to_owned(), BadgeTone::Outline, cx);
    let number = |text: SharedString| muted(div().flex_none(), cx).child(text);
    let line = small(h_flex())
        .min_h(px(20.))
        .gap_1p5()
        .child(status_icon(agent.status, body, cx))
        .child(strong(agent.name.clone()))
        .when_some(agent.label.clone(), |line, label| {
            line.child(muted(div(), cx).min_w_0().truncate().child(SharedString::from(label)))
        })
        .children(agent.phase.as_deref().filter(|phase| !phase.is_empty()).map(outline))
        .children(isolated.map(outline))
        .children(attempts.clone().map(|attempts| badge(attempts, BadgeTone::Filled, cx)))
        .child(div().flex_1())
        .children(spent.clone().map(|spent| number(spent.into())))
        .children(duration.clone().map(number));
    named(line, body, words)
}

/// The latest lines the script logged, under those before them once they are asked for.
fn push_logs(logs: &[std::sync::Arc<str>], shows_all: bool, parts: &mut Parts) {
    let (earlier, recent) = logs.split_at(logs.len().saturating_sub(VISIBLE_LOGS));
    if !earlier.is_empty() {
        let label = plural(earlier.len(), "earlier log line", "earlier log lines");
        push_toggle(EARLIER_LOGS, label, APART, shows_all, parts);
        if shows_all {
            parts.push_text("log", earlier.join("\n"), px(0.), TextTone::Log);
        }
    }
    if !recent.is_empty() {
        let gap = if earlier.is_empty() { APART } else { px(0.) };
        parts.push_text("recent-log", recent.join("\n"), gap, TextTone::Log);
    }
}

/// The line that opens what is left out, whose parts follow it.
fn push_toggle(name: &str, label: String, gap: Pixels, is_open: bool, parts: &mut Parts) {
    let label = SharedString::from(label);
    parts.push(name, is_open, move |body, _, cx| {
        let line = StepLine::new(body.id("line"), label.clone())
            .nested()
            .child(muted(small(div()), cx).child(label.clone()))
            .toggle(is_open, body.set_row_open(!is_open));
        div().pt(gap).child(line).into_any_element()
    });
}
