//! `spawn`: subagents, alone, in parallel or in a chain, or an ultraspawn script that runs them.
//!
//! The open body is rows of its own (`ToolRenderer::parts`): sixteen agents with fifty calls each are
//! eight hundred lines, all of which change while the reader is somewhere among them.

mod agents;
mod script;

use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::*;
use pi_code_client::subagents::{AgentStatus, Spawned};
use serde_json::Value;

use super::{Body, Part, PartView, Target, Tone, ToolCall, ToolLabel, ToolRenderer, plural, truncate};
use crate::views::look::{ICON, Look, MICRO, SMALL_ICON};
use crate::views::{selectable, working_dots};

/// Between the parts that belong together, and between the others.
const NEAR: Pixels = px(2.);
const APART: Pixels = px(8.);
/// The lines of text at `MICRO`.
const LINE: Pixels = px(16.);
/// Longest text drawn as one part, unless a line of it is longer: in lines and in bytes.
const TEXT_LINES: usize = 40;
const TEXT_BYTES: usize = 4_000;

pub struct Spawn;

impl ToolRenderer for Spawn {
    fn label(&self, call: &ToolCall) -> ToolLabel {
        let (count, progress) = match spawned(call) {
            Some(Spawned::Script(script)) => (script.agents.len(), script::progress(script)),
            Some(Spawned::Agents(run)) if !run.agents.is_empty() => {
                (run.agents.len(), agents::progress(run, call.status.is_active()))
            }
            _ => (asked(&call.args).len(), None),
        };
        let mut label = ToolLabel::new(IconName::Bot, call.verb("Running", "Ran", "Agents failed"))
            .target((count > 0).then(|| Target::Text(plural(count, "agent", "agents"))))
            .meta(progress.map(|progress| format!("· {progress}")));
        if runs_script(call) {
            label.tone = Tone::Ultraspawn;
        }
        label
    }

    fn has_parts(&self) -> bool {
        true
    }

    fn parts(&self, call: &ToolCall, is_open: &dyn Fn(&str) -> bool) -> Vec<Part> {
        let mut parts = Parts(Vec::new());
        match spawned(call) {
            Some(Spawned::Script(script)) => script::push_parts(script, call, is_open, &mut parts),
            Some(Spawned::Agents(run)) if !run.agents.is_empty() => agents::push_parts(run, call, &mut parts),
            _ => push_asked(call, &mut parts),
        }
        parts.0
    }
}

/// The agents of the result, or of the latest partial one.
fn spawned(call: &ToolCall) -> Option<&Spawned> {
    let of_result = call.result.as_ref().and_then(|result| result.spawned.as_ref());
    of_result.or_else(|| call.partial.as_ref()?.spawned.as_ref())
}

/// The agents that the call asks for, with their tasks.
fn asked(args: &Value) -> Vec<(&str, &str)> {
    fn text<'a>(of: &'a Value, key: &str) -> Option<&'a str> {
        of.get(key)?.as_str()
    }
    let lists = ["chain", "tasks"].into_iter().filter_map(|key| args.get(key)?.as_array());
    if let Some(tasks) = lists.into_iter().find(|tasks| !tasks.is_empty()) {
        let task = |task| (text(task, "agent").unwrap_or("agent"), text(task, "task").unwrap_or_default());
        return tasks.iter().map(task).collect();
    }
    let agent = text(args, "agent").filter(|agent| !agent.is_empty());
    agent.map(|agent| (agent, text(args, "task").unwrap_or_default())).into_iter().collect()
}

/// Whether the call runs a script. Its raw arguments say so before they are complete.
fn runs_script(call: &ToolCall) -> bool {
    const KEYS: [&str; 2] = ["script", "ultraspawn"];
    let is_script = matches!(spawned(call), Some(Spawned::Script(_)));
    is_script
        || KEYS.iter().any(|key| match &call.args_text {
            Some(text) => {
                let key = format!("\"{key}\"");
                text.match_indices(&key).any(|(at, _)| text[at + key.len()..].trim_start().starts_with(':'))
            }
            None => call.args.get(key).is_some(),
        })
}

/// What is known before an agent runs, or when none did.
fn push_asked(call: &ToolCall, parts: &mut Parts) {
    for (ix, (agent, task)) in asked(&call.args).into_iter().enumerate() {
        let (agent, task) = (SharedString::from(agent.to_owned()), SharedString::from(truncate(task, 120)));
        parts.push(format!("asked-{ix}"), (), move |_, _, cx| {
            let task = div().min_w_0().truncate().text_color(Look::of(cx).muted).child(task.clone());
            let line = small(h_flex()).gap_1p5().child(strong(agent.clone())).child(task);
            apart(ix > 0, line).into_any_element()
        });
    }
    if call.result.is_some() {
        parts.push_result(call);
    } else if call.status.is_active() {
        let is_apart = !parts.0.is_empty();
        parts.push("starting", is_apart, move |_, _, cx| {
            apart(is_apart, muted(small(div()), cx).child("Starting…")).into_any_element()
        });
    }
}

struct Parts(Vec<Part>);

impl Parts {
    /// A part whose height depends on `version`.
    fn push<D>(&mut self, name: impl Into<String>, version: impl Hash, draw: D)
    where
        D: Fn(&Body, &mut Window, &mut App) -> AnyElement + 'static,
    {
        self.push_view(name, version, Drawn { draw, ticks: false });
    }

    /// One that shows something going on while `ticks`.
    fn push_ticking<D>(&mut self, name: impl Into<String>, version: impl Hash, ticks: bool, draw: D)
    where
        D: Fn(&Body, &mut Window, &mut App) -> AnyElement + 'static,
    {
        self.push_view(name, version, Drawn { draw, ticks });
    }

    fn push_view(&mut self, name: impl Into<String>, version: impl Hash, view: impl PartView + 'static) {
        let mut hasher = DefaultHasher::new();
        version.hash(&mut hasher);
        self.0.push(Part { name: name.into(), version: hasher.finish(), view: Rc::new(view) });
    }

    /// Plain text, in as many parts as it takes to draw only what is in sight of a long one. The first
    /// is `gap` below what is above it.
    fn push_text(&mut self, name: &str, text: &str, gap: Pixels, tone: TextTone) {
        for (ix, chunk) in chunks(text).enumerate() {
            let chunk = SharedString::from(chunk.to_owned());
            let gap = if ix == 0 { gap } else { px(0.) };
            self.push(format!("{name}-{ix}"), (chunk.clone(), ix == 0), move |body, _, cx| {
                let look = Look::of(cx);
                let text = small(div()).pt(gap).child(selectable(&body.id("text"), &chunk));
                match tone {
                    TextTone::Plain => text,
                    TextTone::Muted => text.text_color(look.muted),
                    TextTone::Error => text.text_color(look.error_text),
                    TextTone::Log => {
                        look.mono(text).text_size(MICRO).line_height(LINE).text_color(look.muted)
                    }
                }
                .into_any_element()
            });
        }
    }

    /// The text of the call's result.
    fn push_result(&mut self, call: &ToolCall) {
        let text = call.result.as_ref().map(|result| result.content.text()).unwrap_or_default();
        let text = if text.trim().is_empty() { "(no output)" } else { text.trim_end() };
        let tone = if call.has_failed() { TextTone::Error } else { TextTone::Plain };
        let gap = if self.0.is_empty() { px(0.) } else { APART };
        self.push_text("result", text, gap, tone);
    }
}

#[derive(Clone, Copy)]
enum TextTone {
    Plain,
    Muted,
    Error,
    Log,
}

/// A part that a function draws.
struct Drawn<D> {
    draw: D,
    ticks: bool,
}

impl<D: Fn(&Body, &mut Window, &mut App) -> AnyElement> PartView for Drawn<D> {
    fn render(&self, body: &Body, window: &mut Window, cx: &mut App) -> AnyElement {
        (self.draw)(body, window, cx)
    }

    fn ticks(&self) -> bool {
        self.ticks
    }
}

/// The text cut at the ends of lines, without the line breaks between the pieces.
fn chunks(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = Some(text);
    std::iter::from_fn(move || {
        let text = rest?;
        let ends = text.match_indices('\n').map(|(at, _)| at).take(TEXT_LINES);
        let end = ends.enumerate().take_while(|(ix, at)| *ix == 0 || *at <= TEXT_BYTES).last();
        let is_whole = text.len() <= TEXT_BYTES && text.matches('\n').nth(TEXT_LINES - 1).is_none();
        let Some((_, end)) = end.filter(|_| !is_whole) else { return rest.take() };
        rest = Some(&text[end + 1..]);
        Some(&text[..end])
    })
}

fn small<E: Styled>(element: E) -> E {
    element.text_size(MICRO).line_height(LINE)
}

fn muted<E: Styled>(element: E, cx: &App) -> E {
    element.text_color(Look::of(cx).muted)
}

fn strong(text: impl Into<SharedString>) -> Div {
    div().flex_none().font_weight(FontWeight::MEDIUM).child(text.into())
}

/// `content` below what is above it.
fn apart(is_apart: bool, content: impl IntoElement) -> Div {
    div().pt(if is_apart { APART } else { px(0.) }).child(content)
}

/// What a screen reader says of a line.
fn named(line: Div, body: &Body, words: Vec<String>) -> impl IntoElement + use<> {
    let words = words.into_iter().filter(|word| !word.is_empty()).collect::<Vec<_>>();
    line.id(body.id("line")).role(Role::Label).aria_label(words.join(" ")).test_support()
}

/// How an agent or a phase is doing. While one runs, the part has to tick.
fn status_icon(status: AgentStatus, body: &Body, cx: &App) -> Div {
    let look = Look::of(cx);
    let icon = |icon, color| Icon::new(icon).size(SMALL_ICON).text_color(color).into_any_element();
    h_flex().flex_none().w(ICON).justify_center().child(match status {
        AgentStatus::Queued => icon(IconName::CircleDashed, look.muted),
        AgentStatus::Running => working_dots(body.working_since(cx), cx).into_any_element(),
        AgentStatus::Done => icon(IconName::Check, look.done),
        AgentStatus::Failed => icon(IconName::X, look.error),
    })
}

fn status_name(status: AgentStatus) -> &'static str {
    match status {
        AgentStatus::Queued => "Queued",
        AgentStatus::Running => "Running",
        AgentStatus::Done => "Done",
        AgentStatus::Failed => "Failed",
    }
}

#[derive(Clone, Copy)]
enum BadgeTone {
    Outline,
    Filled,
    Error,
}

fn badge(text: impl Into<SharedString>, tone: BadgeTone, cx: &App) -> Div {
    let look = Look::of(cx);
    let badge = small(h_flex())
        .flex_none()
        .h(px(20.))
        .px_2()
        .rounded_full()
        .border_1()
        .border_color(transparent_black())
        .font_weight(FontWeight::MEDIUM)
        .child(text.into());
    match tone {
        BadgeTone::Outline => badge.border_color(look.hairline),
        BadgeTone::Filled => badge.bg(look.chip),
        BadgeTone::Error => badge.bg(look.error_soft).text_color(look.error_text),
    }
}

/// Why an agent failed.
fn failure(id: SharedString, text: &SharedString, cx: &App) -> Div {
    let look = Look::of(cx);
    let icon = Icon::new(IconName::CircleAlert).size(px(12.)).text_color(look.error);
    small(div())
        .flex()
        .items_start()
        .gap_1()
        .text_color(look.error_text)
        .child(div().flex_none().pt_0p5().child(icon))
        .child(selectable(&id, text).flex_1().min_w_0())
}

/// "$0.0123".
fn cost(cost: f64) -> String {
    format!("${cost:.4}")
}

#[cfg(test)]
mod tests;
