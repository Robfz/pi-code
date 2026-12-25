//! What a `spawn` result says of its subagents: a port of the web client's `lib/subagent-details.ts`,
//! and of what `tools/subagent.tsx` reads of an agent's conversation.
//!
//! Every update of a running call has all that its agents read and thought so far. Kept of it are the
//! agents' calls, how they went, and their last text.

use std::collections::HashMap;
use std::sync::Arc;

use serde::Deserialize as _;
use serde_json::Value;

use crate::protocol::Content;
use crate::tool_result::{ToolPayload, subagent_cost};

#[derive(Clone, Debug, PartialEq)]
pub enum Spawned {
    Agents(Subagents),
    Script(Ultraspawn),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    Single,
    Parallel,
    Chain,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Subagents {
    pub mode: Mode,
    pub agents: Vec<Arc<Subagent>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Subagent {
    pub name: Arc<str>,
    /// Where the agent is defined; "unknown" until it runs.
    pub source: Option<Arc<str>>,
    pub task: Arc<str>,
    /// -1 before it has run, or while it does.
    pub exit_code: f64,
    pub stop_reason: Option<Arc<str>>,
    pub error: Option<Arc<str>>,
    pub stderr: Option<Arc<str>>,
    /// None while it runs.
    pub duration_ms: Option<f64>,
    pub model: Option<Arc<str>>,
    pub usage: Usage,
    /// Its place in a chain, from 1.
    pub step: Option<f64>,
    pub calls: Vec<SubagentCall>,
    /// Its last text: its answer, once it is done.
    pub output: Arc<str>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Usage {
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub cache_write: f64,
    pub cost: f64,
    pub context_tokens: f64,
    pub turns: f64,
}

#[derive(Clone, Debug)]
pub struct SubagentCall {
    pub tool: Arc<str>,
    pub args: Arc<Value>,
    /// None until the agent has it.
    pub result: Option<Arc<ToolPayload>>,
    pub is_error: bool,
}

impl PartialEq for SubagentCall {
    fn eq(&self, other: &Self) -> bool {
        (&self.tool, &self.args, self.result.is_some(), self.is_error)
            == (&other.tool, &other.args, other.result.is_some(), other.is_error)
    }
}

/// A script that runs agents.
#[derive(Clone, Debug, PartialEq)]
pub struct Ultraspawn {
    pub name: Arc<str>,
    pub status: ScriptStatus,
    pub phases: Vec<Phase>,
    pub agents: Vec<ScriptAgent>,
    /// The agents that started running.
    pub spawned: usize,
    pub logs: Vec<Arc<str>>,
    /// Of every process it ran.
    pub cost: f64,
    pub error: Option<Arc<str>>,
    pub time: Span,
}

/// When something started and ended, on the server's clock.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Span {
    pub started_at: Option<f64>,
    pub ended_at: Option<f64>,
}

impl Span {
    fn read(value: &Value) -> Self {
        Self { started_at: number(value, "startedAt"), ended_at: number(value, "endedAt") }
    }

    /// How long it took, once it has ended.
    pub fn duration_ms(&self) -> Option<f64> {
        Some(self.ended_at? - self.started_at?)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScriptStatus {
    Running,
    Done,
    Failed,
    Aborted,
    /// Refused before it ran.
    Canceled,
}

impl ScriptStatus {
    pub fn name(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Aborted => "aborted",
            Self::Canceled => "canceled",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Phase {
    pub name: Arc<str>,
    pub is_running: bool,
    pub time: Span,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AgentStatus {
    Queued,
    Running,
    Done,
    Failed,
}

/// An `agent()` call of a script.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptAgent {
    pub name: Arc<str>,
    pub label: Option<Arc<str>>,
    pub phase: Option<Arc<str>>,
    /// The place of its phase in `Ultraspawn::phases`.
    pub phase_ix: Option<usize>,
    pub status: AgentStatus,
    /// Why it failed, in a word.
    pub reason: Option<Arc<str>>,
    pub error: Option<Arc<str>>,
    pub time: Span,
    pub attempts: u64,
    pub cost: f64,
    pub is_isolated: bool,
}

fn text(value: &Value, key: &str) -> Option<Arc<str>> {
    value.get(key)?.as_str().map(Into::into)
}

fn number(value: &Value, key: &str) -> Option<f64> {
    value.get(key)?.as_f64()
}

/// The objects in the list `key`.
fn objects<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    let items = value.get(key).and_then(Value::as_array).into_iter().flatten();
    items.filter(|item| item.is_object())
}

impl Spawned {
    /// None without a mode that is known, as in the `details` of a call that threw.
    pub fn read(details: &Value) -> Option<Self> {
        let mode = match details.get("mode")?.as_str()? {
            "single" => Mode::Single,
            "parallel" => Mode::Parallel,
            "chain" => Mode::Chain,
            "ultraspawn" => return Some(Self::Script(Ultraspawn::read(details))),
            _ => return None,
        };
        let agents = objects(details, "results").map(|result| Arc::new(Subagent::read(result)));
        Some(Self::Agents(Subagents { mode, agents: agents.collect() }))
    }

    /// How many agents ran, run or wait to.
    pub fn agent_count(&self) -> usize {
        match self {
            Self::Agents(agents) => agents.agents.len(),
            Self::Script(script) => script.agents.len(),
        }
    }
}

impl Subagent {
    fn read(result: &Value) -> Self {
        let messages = result.get("messages").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
        let usage = |key: &str| result.get("usage").and_then(|usage| number(usage, key)).unwrap_or(0.);
        Self {
            name: text(result, "agent").unwrap_or_else(|| "agent".into()),
            source: text(result, "agentSource"),
            task: text(result, "task").unwrap_or_default(),
            exit_code: number(result, "exitCode").unwrap_or(0.),
            stop_reason: text(result, "stopReason"),
            error: text(result, "errorMessage"),
            stderr: text(result, "stderr"),
            duration_ms: number(result, "durationMs"),
            model: text(result, "model"),
            usage: Usage {
                input: usage("input"),
                output: usage("output"),
                cache_read: usage("cacheRead"),
                cache_write: usage("cacheWrite"),
                cost: usage("cost"),
                context_tokens: usage("contextTokens"),
                turns: usage("turns"),
            },
            step: number(result, "step"),
            calls: calls(messages),
            output: last_text(messages),
        }
    }
}

/// The parts of what an agent said, in order.
fn said(messages: &[Value]) -> impl DoubleEndedIterator<Item = &Value> {
    let answers = messages.iter().filter(|message| message["role"] == "assistant");
    answers.flat_map(|message| message["content"].as_array().into_iter().flatten())
}

fn last_text(messages: &[Value]) -> Arc<str> {
    let texts = said(messages).filter(|part| part["type"] == "text").filter_map(|part| part["text"].as_str());
    texts.rev().find(|text| !text.is_empty()).unwrap_or_default().into()
}

/// An agent's calls, each with its result once the agent has it.
fn calls(messages: &[Value]) -> Vec<SubagentCall> {
    let results = messages.iter().filter(|message| message["role"] == "toolResult");
    let results: HashMap<&str, &Value> =
        results.filter_map(|result| Some((result["toolCallId"].as_str()?, result))).collect();
    let call = |part: &Value| {
        let tool = part["name"].as_str().filter(|_| part["type"] == "toolCall")?;
        let id = part["id"].as_str().filter(|id| !id.is_empty());
        let result = id.and_then(|id| results.get(id));
        Some(SubagentCall {
            tool: tool.into(),
            args: Arc::new(part.get("arguments").cloned().unwrap_or_default()),
            result: result.map(|result| Arc::new(call_result(tool, result))),
            is_error: result.is_some_and(|result| result["isError"] == true),
        })
    };
    said(messages).filter_map(call).collect()
}

/// What a call's line says of its result: why it failed, or how much was found.
fn call_result(tool: &str, result: &Value) -> ToolPayload {
    let is_told = result["isError"] == true || ["grep", "find", "ls"].contains(&tool);
    let content = result.get("content").filter(|_| is_told);
    let mut content = content.and_then(|content| Content::deserialize(content).ok()).unwrap_or_default();
    content.0.retain(|block| matches!(block, crate::protocol::Block::Text { .. }));
    ToolPayload::new(tool, content, &result["details"])
}

impl Ultraspawn {
    fn read(details: &Value) -> Self {
        let agents: Vec<ScriptAgent> = objects(details, "agents").map(ScriptAgent::read).collect();
        let started = || agents.iter().filter(|agent| agent.status != AgentStatus::Queued).count();
        let logs = details.get("logs").and_then(Value::as_array).into_iter().flatten();
        Self {
            name: text(details, "name").unwrap_or_else(|| "inline".into()),
            status: match details["status"].as_str().unwrap_or_default() {
                "done" => ScriptStatus::Done,
                "failed" => ScriptStatus::Failed,
                "aborted" => ScriptStatus::Aborted,
                "canceled" => ScriptStatus::Canceled,
                _ => ScriptStatus::Running,
            },
            phases: objects(details, "phases").map(Phase::read).collect(),
            spawned: number(details, "spawned").map_or_else(started, |spawned| spawned as usize),
            agents,
            logs: logs.filter_map(Value::as_str).map(Into::into).collect(),
            cost: subagent_cost(details),
            error: text(details, "error"),
            time: Span::read(details),
        }
    }
}

impl Phase {
    fn read(phase: &Value) -> Self {
        Self {
            name: text(phase, "name").unwrap_or_else(|| "phase".into()),
            is_running: phase["status"] == "running",
            time: Span::read(phase),
        }
    }
}

impl ScriptAgent {
    fn read(agent: &Value) -> Self {
        Self {
            name: text(agent, "agent").unwrap_or_else(|| "agent".into()),
            label: text(agent, "label"),
            phase: text(agent, "phase"),
            phase_ix: agent["phaseIndex"].as_u64().map(|ix| ix as usize),
            status: match agent["status"].as_str().unwrap_or_default() {
                "running" => AgentStatus::Running,
                "done" => AgentStatus::Done,
                "failed" => AgentStatus::Failed,
                _ => AgentStatus::Queued,
            },
            reason: text(agent, "reason"),
            error: text(agent, "error"),
            time: Span::read(agent),
            attempts: agent["attempts"].as_u64().unwrap_or(0),
            cost: number(agent, "cost").unwrap_or(0.),
            is_isolated: agent["isolated"] == true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn script(details: Value) -> Ultraspawn {
        match Spawned::read(&details) {
            Some(Spawned::Script(script)) => script,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_agents_conversation_is_kept_as_its_calls_and_its_last_text() {
        let text = |text: &str| json!({ "type": "text", "text": text });
        let call = |id: &str, tool: &str| json!({ "type": "toolCall", "id": id, "name": tool, "arguments": { "path": id } });
        let result = |id: &str, is_error: bool, details: Value| {
            json!({ "role": "toolResult", "toolCallId": id, "isError": is_error, "details": details,
                "content": [text("out"), { "type": "image", "data": "AQID", "mimeType": "image/png" }] })
        };
        let messages = json!([
            { "role": "user", "content": [text("The task")] },
            { "role": "assistant", "content": [
                { "type": "thinking", "thinking": "Hm" }, text("Reading."), call("a", "read"), call("b", "read"),
                call("c", "grep"), call("d", "edit"), call("", "read"), { "type": "toolCall", "id": "e" } ] },
            result("a", false, Value::Null),
            result("b", true, Value::Null),
            result("c", false, Value::Null),
            result("d", false, json!({ "patch": "+a", "diff": "+a" })),
            result("", false, Value::Null),
            { "role": "assistant", "content": [text("Done.")] },
            { "role": "assistant", "content": [text("")] },
        ]);
        let details = json!({ "mode": "single", "results": [
            { "agent": "scout", "task": "Look", "usage": { "cost": 0.5, "turns": 2 }, "messages": messages }, null] });
        let Some(Spawned::Agents(Subagents { mode: Mode::Single, agents })) = Spawned::read(&details) else {
            panic!("a single agent");
        };
        let [agent] = &agents[..] else { panic!("{agents:?}") };
        assert_eq!((&*agent.name, &*agent.task, &*agent.output), ("scout", "Look", "Done."));
        assert_eq!((agent.exit_code, agent.duration_ms, agent.usage.cost), (0., None, 0.5));
        let results = agent.calls.iter().map(|call| {
            let result = call.result.as_ref().map(|result| {
                assert_eq!(result.content.images().count(), 0);
                (result.content.text().to_string(), result.details().cloned())
            });
            (&*call.tool, call.is_error, result)
        });
        let kept = |text: &str, details: Option<Value>| Some((text.to_owned(), details));
        assert_eq!(
            results.collect::<Vec<_>>(),
            [
                ("read", false, kept("", None)),
                ("read", true, kept("out", None)),
                ("grep", false, kept("out", None)),
                ("edit", false, kept("", Some(json!({ "patch": "+a" })))),
                ("read", false, None),
            ]
        );
        assert_eq!(*agent.calls[0].args, json!({ "path": "a" }));
    }

    #[test]
    fn a_script_is_read_with_its_phases_agents_and_logs() {
        let script = script(json!({
            "mode": "ultraspawn", "name": "review", "script": "return 1", "status": "running",
            "phases": [{ "name": "scan", "status": "done", "startedAt": 1, "endedAt": 5, "spawned": 1 }],
            "agents": [{ "id": 0, "agent": "scout", "label": "a", "phase": "scan", "phaseIndex": 0, "status": "failed",
                "reason": "timeout", "error": "took too long", "startedAt": 1, "endedAt": 4, "attempts": 2,
                "cost": 0.1, "isolated": true }],
            "spawned": 1, "logs": ["hello"], "results": [{ "usage": { "cost": 0.06 } }, { "usage": { "cost": 0.04 } }],
            "startedAt": 1,
        }));
        let span = |started, ended| Span { started_at: Some(started), ended_at: ended };
        assert_eq!(
            script,
            Ultraspawn {
                name: "review".into(),
                status: ScriptStatus::Running,
                phases: vec![Phase { name: "scan".into(), is_running: false, time: span(1., Some(5.)) }],
                agents: vec![ScriptAgent {
                    name: "scout".into(),
                    label: Some("a".into()),
                    phase: Some("scan".into()),
                    phase_ix: Some(0),
                    status: AgentStatus::Failed,
                    reason: Some("timeout".into()),
                    error: Some("took too long".into()),
                    time: span(1., Some(4.)),
                    attempts: 2,
                    cost: 0.1,
                    is_isolated: true,
                }],
                spawned: 1,
                logs: vec!["hello".into()],
                cost: 0.1,
                error: None,
                time: span(1., None),
            }
        );
    }

    #[test]
    fn malformed_details_are_tolerated() {
        for details in [json!(null), json!("x"), json!({}), json!({ "mode": "other", "results": [] })] {
            assert_eq!(Spawned::read(&details), None);
        }
        let read =
            script(json!({ "mode": "ultraspawn", "status": "weird", "phases": [null, { "status": 3 }],
            "agents": "nope", "logs": ["ok", 1, null], "results": [{ "usage": { "cost": "1" } }] }));
        assert_eq!(
            (&*read.name, read.status, read.spawned, read.cost),
            ("inline", ScriptStatus::Running, 0, 0.)
        );
        assert_eq!(
            (read.phases.len(), &*read.phases[0].name, read.phases[0].is_running),
            (1, "phase", false)
        );
        assert_eq!((read.agents.len(), read.logs), (0, vec!["ok".into()]));
        let read =
            script(json!({ "mode": "ultraspawn", "agents": [{ "status": "x" }, 5, { "status": "done" }] }));
        let agents = read.agents.iter().map(|agent| (&*agent.name, agent.status));
        assert_eq!(
            agents.collect::<Vec<_>>(),
            [("agent", AgentStatus::Queued), ("agent", AgentStatus::Done)]
        );
        assert_eq!(read.spawned, 1);
    }
}
