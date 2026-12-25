//! Subagents run by the call itself: each with its task, its calls and its answer.

use std::sync::Arc;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::subagents::{AgentStatus, Mode, Subagent, SubagentCall, Subagents, Usage};
use pi_code_client::turns::CallStatus;

use super::{APART, BadgeTone, Parts, TextTone};
use super::{apart, badge, failure, muted, named, plain, small, status_icon, status_name, strong};
use crate::format;
use crate::tools::{Body, NamedText, PartView, ToolCall, truncate};
use crate::views::look::Look;
use crate::views::tool_line::tool_line;
use crate::views::{StepLine, selectable};

/// Between the parts of an agent.
const GAP: Pixels = px(6.);

const TASK: &str = "task";
const OUTPUT: &str = "output";

/// How an agent does. One that waits in a parallel run has an exit code already, -1; one that runs has
/// no duration.
pub fn status(agent: &Subagent, is_active: bool) -> AgentStatus {
    let has_failed =
        agent.exit_code != 0. || matches!(agent.stop_reason.as_deref(), Some("error" | "aborted"));
    match agent.duration_ms {
        _ if is_active && agent.exit_code == -1. => AgentStatus::Running,
        None if is_active => AgentStatus::Running,
        _ if has_failed => AgentStatus::Failed,
        _ => AgentStatus::Done,
    }
}

/// How far several agents are.
pub fn progress(run: &Subagents, is_active: bool) -> Option<String> {
    let count = |status: AgentStatus| {
        run.agents.iter().filter(|agent| self::status(agent, is_active) == status).count()
    };
    let (total, running) = (run.agents.len(), count(AgentStatus::Running));
    let succeeded = count(AgentStatus::Done);
    let done = total - running;
    Some(match run.mode {
        Mode::Single => return None,
        Mode::Parallel if running > 0 => format!("{done}/{total} done, {running} running"),
        Mode::Parallel => format!("{succeeded}/{total} succeeded"),
        Mode::Chain if running > 0 => format!("step {} running", done + 1),
        Mode::Chain => format!("{succeeded}/{total} steps"),
    })
}

/// "2 turns ↑3.9k ↓218 $0.0051 ctx:2.1k".
fn usage_text(usage: &Usage) -> String {
    let tokens = |mark: &str, count: f64| (count != 0.).then(|| format!("{mark}{}", format::tokens(count)));
    let turns = usage.turns;
    let words = [
        (turns != 0.).then(|| format!("{turns} turn{}", if turns > 1. { "s" } else { "" })),
        tokens("↑", usage.input),
        tokens("↓", usage.output),
        tokens("R", usage.cache_read),
        tokens("W", usage.cache_write),
        (usage.cost != 0.).then(|| super::cost(usage.cost)),
        tokens("ctx:", usage.context_tokens),
    ];
    words.into_iter().flatten().collect::<Vec<_>>().join(" ")
}

/// Of all agents, but for the size of their contexts.
fn total(agents: &[Arc<Subagent>]) -> Usage {
    agents.iter().fold(Usage::default(), |total, agent| Usage {
        input: total.input + agent.usage.input,
        output: total.output + agent.usage.output,
        cache_read: total.cache_read + agent.usage.cache_read,
        cache_write: total.cache_write + agent.usage.cache_write,
        cost: total.cost + agent.usage.cost,
        turns: total.turns + agent.usage.turns,
        context_tokens: 0.,
    })
}

pub fn push_parts(run: &Subagents, call: &ToolCall, parts: &mut Parts) {
    let is_active = call.status.is_active();
    let progress = progress(run, is_active);
    if let Some(progress) = progress {
        let mode = if run.mode == Mode::Chain { "chain" } else { "parallel" };
        let text = SharedString::from(format!("{mode} · {progress}"));
        parts.push("mode", (), move |body, _, cx| {
            named(muted(small(div()), cx).child(text.clone()), body, vec![text.to_string()])
                .into_any_element()
        });
    }
    for (ix, agent) in run.agents.iter().enumerate() {
        push_agent(ix, agent, status(agent, is_active), run.mode, call, parts);
    }
    let usage = usage_text(&total(&run.agents));
    if run.mode != Mode::Single && !is_active && !usage.is_empty() {
        parts.push_text("total", format!("Total: {usage}"), APART, TextTone::Muted);
    }
    if call.error().is_some() {
        parts.push_result(call);
    }
}

fn push_agent(
    ix: usize,
    agent: &Arc<Subagent>,
    status: AgentStatus,
    mode: Mode,
    call: &ToolCall,
    parts: &mut Parts,
) {
    let name = format!("agent-{ix}");
    let is_running = status == AgentStatus::Running;
    let shown = agent.clone();
    let is_under = !parts.0.is_empty();
    let version = (ix, is_under, agent.task.clone());
    parts.push_ticking(name.clone(), version, is_running, move |body, _, cx| {
        let head = v_flex().child(head(&shown, status, mode, body, cx));
        let head = head.when(!shown.task.is_empty(), |head| head.child(task(&shown.task, body, cx)));
        // A hairline between agents.
        let hairline = Look::of(cx).hairline;
        let head = head.when(ix > 0, |head| head.border_t_1().border_color(hairline).pt(APART));
        apart(is_under, head).into_any_element()
    });
    for (ix, nested) in agent.calls.iter().enumerate() {
        let nested = nested_call(nested, is_running, &call.cwd);
        let is_active = nested.status.is_active();
        parts.push_ticking(format!("{name}:call-{ix}"), ix == 0, is_active, move |body, window, cx| {
            let line = tool_line(body.id("line"), &nested, body, window, cx).nested();
            div().when(ix == 0, |line| line.pt(GAP)).child(line).into_any_element()
        });
    }
    let end = AgentEnd::new(agent, status);
    if !end.is_empty() {
        let version = (&end.failure, &end.output, end.is_waiting, &end.usage);
        parts.push_view(format!("{name}:end"), version, end.clone());
    }
}

/// A call of an agent, as the shared line and its tool's renderer take it.
fn nested_call(call: &SubagentCall, agent_runs: bool, cwd: &SharedString) -> ToolCall {
    ToolCall {
        name: call.tool.clone(),
        args: call.args.clone(),
        args_text: None,
        status: match &call.result {
            Some(_) if call.is_error => CallStatus::Failed,
            None if agent_runs => CallStatus::Running,
            _ => CallStatus::Done,
        },
        result: call.result.clone(),
        partial: None,
        duration_ms: None,
        started_at: None,
        curator_url: None,
        cwd: cwd.clone(),
    }
}

/// The agent's line: how it does, its place in the chain, its name, where it is from, why it stopped
/// and how long it took.
fn head(
    agent: &Subagent,
    status: AgentStatus,
    mode: Mode,
    body: &Body,
    cx: &App,
) -> impl IntoElement + use<> {
    let step = agent.step.filter(|_| mode == Mode::Chain).map(|step| format!("Step {step}"));
    let source = agent.source.as_deref().filter(|source| !["", "unknown"].contains(source));
    let reason = agent.stop_reason.as_deref().filter(|_| status == AgentStatus::Failed);
    let duration = agent.duration_ms.map(format::duration);
    let words =
        [Some(status_name(status)), step.as_deref(), Some(&*agent.name), source, reason, duration.as_deref()];
    let words = words.into_iter().flatten().map(str::to_owned).collect();
    let line = small(h_flex())
        .h(px(20.))
        .gap_1p5()
        .child(status_icon(status, body, cx))
        .children(step.map(|step| muted(div().flex_none(), cx).child(step)))
        .child(strong(agent.name.clone()).flex_shrink(1.).min_w_0().truncate())
        .children(source.map(|source| badge(source.to_owned(), BadgeTone::Outline, cx)))
        .children(reason.map(|reason| badge(reason.to_owned(), BadgeTone::Error, cx)))
        .child(div().flex_1())
        .children(duration.map(|duration| muted(div().flex_none(), cx).child(duration)));
    named(line, body, words)
}

/// The task's first line, which opens to all of it.
fn task(task: &Arc<str>, body: &Body, cx: &mut App) -> Div {
    // In a chain, where the answer of the step before goes.
    let short = SharedString::from(truncate(task.replace("{previous}", "").trim(), 120));
    let is_open = body.is_open(TASK, false, cx);
    let line = StepLine::new(body.id(TASK), format!("Task: {short}"))
        .nested()
        .child(muted(small(div()), cx).min_w_0().truncate().child(short))
        .toggle(is_open, body.set_open(TASK, !is_open));
    let text = is_open.then(|| {
        let text = plain("task-text", &task.clone().into(), body, cx);
        muted(small(div()), cx).pb_1().child(text)
    });
    div().pt(GAP).child(line).children(text)
}

/// What is under an agent's calls: why it failed, its answer, and what it used.
#[derive(Clone)]
pub struct AgentEnd {
    pub failure: Option<SharedString>,
    pub output: SharedString,
    /// There is nothing to show of an agent that runs.
    pub is_waiting: bool,
    pub usage: SharedString,
}

impl AgentEnd {
    pub fn new(agent: &Subagent, status: AgentStatus) -> Self {
        let output = agent.output.trim();
        let error = agent.error.as_deref().filter(|error| !error.is_empty());
        let error = error.or_else(|| agent.stderr.as_deref().filter(|_| agent.output.is_empty()));
        let error = error.filter(|error| status == AgentStatus::Failed && !error.is_empty());
        let usage = [usage_text(&agent.usage), agent.model.as_deref().unwrap_or_default().to_owned()];
        let usage = usage.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>();
        Self {
            failure: error.map(|error| error.trim().to_owned().into()),
            // Shared, unless it has to be cut.
            output: if output.len() == agent.output.len() {
                agent.output.clone().into()
            } else {
                output.to_owned().into()
            },
            is_waiting: status == AgentStatus::Running && agent.output.is_empty() && agent.calls.is_empty(),
            usage: usage.join(" · ").into(),
        }
    }

    fn is_empty(&self) -> bool {
        self.failure.is_none() && self.output.is_empty() && !self.is_waiting && self.usage.is_empty()
    }
}

impl PartView for AgentEnd {
    fn render(&self, body: &Body, _: &mut Window, cx: &mut App) -> AnyElement {
        let failure = self.failure.as_ref().map(|text| failure(body.id("failure"), text, cx));
        let output = (!self.output.is_empty())
            .then(|| small(div()).child(body.markdown(OUTPUT, self.output.clone(), cx)));
        let waiting = self.is_waiting.then(|| muted(small(div()), cx).child("Running…"));
        let usage = (!self.usage.is_empty())
            .then(|| muted(small(div()), cx).child(selectable(&body.id("usage"), &self.usage)));
        v_flex()
            .pt(GAP)
            .gap(GAP)
            .children(failure)
            .children(output)
            .children(waiting)
            .children(usage)
            .into_any_element()
    }

    fn markdown(&self) -> Option<NamedText> {
        (!self.output.is_empty()).then(|| (OUTPUT.into(), self.output.clone()))
    }
}
