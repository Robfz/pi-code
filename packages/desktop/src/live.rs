//! Port of `packages/protocol/src/live.ts`: the in-flight state of a conversation, reduced from the
//! same events as the server's. `tests/oracle.rs` checks every step against the TypeScript reducer.

use std::collections::{BTreeMap, HashSet};

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::protocol::{
    AssistantEvent, AssistantMessage, Entry, EntryBody, Message, PiEvent, ServerEvent, ToolCall, present,
};

const MAX_NOTICES: usize = 20;
const MAX_THINKING_DURATIONS: usize = 500;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LiveRun {
    pub active: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compaction: Option<Compaction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry: Option<Retry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Compaction {
    pub reason: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Retry {
    pub attempt: f64,
    pub max_attempts: f64,
    pub delay_ms: f64,
    pub error_message: String,
    pub started_at: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[expect(clippy::large_enum_variant, reason = "a message has a handful of blocks")]
pub enum StreamingBlock {
    Text {
        text: String,
        done: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        started_at: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        ended_at: Option<f64>,
    },
    Thinking {
        text: String,
        done: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        started_at: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        ended_at: Option<f64>,
    },
    ToolCall {
        id: String,
        name: String,
        args_text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        call: Option<ToolCall>,
        #[serde(skip_serializing_if = "Option::is_none")]
        started_at: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        ended_at: Option<f64>,
    },
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct StreamingMessage {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<f64>,
    pub blocks: BTreeMap<u32, StreamingBlock>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolStatus {
    Running,
    Done,
    Error,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolRun {
    pub tool_name: String,
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub args: Option<Value>,
    pub status: ToolStatus,
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub partial_result: Option<Value>,
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingDialog {
    pub request: Value,
    pub received_at: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<f64>,
}

impl PendingDialog {
    pub fn id(&self) -> Option<&str> {
        self.request.get("id")?.as_str()
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Widget {
    pub lines: Vec<String>,
    pub placement: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Notice {
    pub id: String,
    pub message: String,
    pub kind: String,
    pub at: f64,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BashRun {
    pub command: String,
    pub output: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub done: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exclude_from_context: Option<bool>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Queue {
    pub steering: Vec<String>,
    pub follow_up: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct EditorText {
    pub text: String,
    pub nonce: u64,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LiveState {
    pub run: LiveRun,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub streaming: Option<StreamingMessage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_user: Option<Value>,
    pub tools: IndexMap<String, ToolRun>,
    pub curator: IndexMap<String, String>,
    pub queue: Queue,
    pub dialogs: Vec<PendingDialog>,
    pub statuses: IndexMap<String, String>,
    pub widgets: IndexMap<String, Widget>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub editor_text: Option<EditorText>,
    pub notices: Vec<Notice>,
    pub bash: IndexMap<String, BashRun>,
    pub thinking_ms: IndexMap<String, f64>,
}

pub fn thinking_key(timestamp: f64, index: u32) -> String {
    format!("{timestamp}:{index}")
}

fn text_of(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

impl LiveState {
    pub fn reduce(&mut self, event: &ServerEvent) {
        match event {
            ServerEvent::Pi { event, received_at } => self.reduce_pi(event, *received_at),
            ServerEvent::UiRequest { request, received_at } => self.reduce_ui_request(request, *received_at),
            ServerEvent::UiResolved { id } => {
                self.dialogs.retain(|d| d.request.get("id").and_then(Value::as_str) != Some(id));
            }
            ServerEvent::EntriesAppended { entries, leaf_id } => {
                self.commit_entries(entries);
                // Tree navigation: the leaf isn't the last appended entry, or a branch was summarised.
                let moved = entries.last().is_none_or(|e| Some(&e.id) != leaf_id.as_ref())
                    || entries.iter().any(|e| matches!(e.body, EntryBody::BranchSummary { .. }));
                if moved {
                    self.drop_settled();
                }
            }
            ServerEvent::TranscriptReset { .. } => {
                self.streaming = None;
                self.pending_user = None;
                self.drop_settled();
            }
            ServerEvent::Curator { tool_call_id, url } => {
                self.curator.insert(tool_call_id.clone(), url.clone());
            }
            ServerEvent::BashOutput { id, delta, command, exclude_from_context } => {
                let run = self.bash_run(id, command, *exclude_from_context);
                run.output.push_str(delta);
            }
            ServerEvent::BashDone { id, result, command, exclude_from_context } => {
                self.bash_run(id, command, *exclude_from_context).done = Some(result.clone());
            }
            ServerEvent::LiveReset => {
                self.settle();
                self.pending_user = None;
                self.tools.clear();
                self.curator.clear();
                self.queue = Queue::default();
                self.dialogs.clear();
                self.bash.clear();
            }
            ServerEvent::AgentStatus { agent } if agent.status == "exited" => self.settle(),
            _ => {}
        }
    }

    fn bash_run(&mut self, id: &str, command: &Option<String>, exclude: Option<bool>) -> &mut BashRun {
        let run = self.bash.entry(id.to_owned()).or_default();
        if let Some(command) = command {
            run.command.clone_from(command);
        }
        run.exclude_from_context = exclude.or(run.exclude_from_context);
        run
    }

    fn reduce_pi(&mut self, event: &PiEvent, at: Option<f64>) {
        match event {
            PiEvent::AgentStart => {
                self.run.last_error = None;
                self.run.active = true;
                self.run.started_at = at;
            }
            PiEvent::AgentSettled => self.settle(),
            PiEvent::MessageStart { message } => match message.get("role").and_then(Value::as_str) {
                Some("user") => self.pending_user = Some(message.clone()),
                Some("assistant") => {
                    self.streaming = Some(StreamingMessage {
                        timestamp: message.get("timestamp").and_then(Value::as_f64),
                        blocks: BTreeMap::new(),
                    });
                }
                _ => {}
            },
            PiEvent::MessageEnd { message } => match message.get("role").and_then(Value::as_str) {
                // Only refreshes a message still pending: its entry may be committed already.
                Some("user") if self.pending_user.is_some() => self.pending_user = Some(message.clone()),
                Some("assistant") => {
                    self.streaming = None;
                    let stop = AssistantMessage {
                        stop_reason: text_of(message, "stopReason"),
                        error_message: text_of(message, "errorMessage"),
                        ..Default::default()
                    };
                    if stop.effective_stop_reason() == "error" {
                        self.run.last_error =
                            Some(stop.error_message.unwrap_or_else(|| "Unknown error".into()));
                    }
                }
                _ => {}
            },
            PiEvent::MessageUpdate { assistant_message_event } => {
                self.reduce_message_update(assistant_message_event, at);
            }
            PiEvent::ToolExecutionStart { tool_call_id, tool_name, args } => {
                self.tools.insert(
                    tool_call_id.clone(),
                    ToolRun {
                        tool_name: tool_name.clone(),
                        args: args.clone(),
                        status: ToolStatus::Running,
                        partial_result: None,
                        result: None,
                        started_at: at,
                        duration_ms: None,
                    },
                );
            }
            PiEvent::ToolExecutionUpdate { tool_call_id, tool_name, args, partial_result } => {
                let prev = self.tools.get(tool_call_id);
                let run = ToolRun {
                    tool_name: tool_name.clone(),
                    args: prev.and_then(|p| p.args.clone()).filter(|a| !a.is_null()).or_else(|| args.clone()),
                    status: ToolStatus::Running,
                    partial_result: partial_result.clone(),
                    result: None,
                    started_at: prev.and_then(|p| p.started_at),
                    duration_ms: None,
                };
                self.tools.insert(tool_call_id.clone(), run);
            }
            PiEvent::ToolExecutionEnd { tool_call_id, tool_name, is_error, result, duration_ms } => {
                let prev = self.tools.get(tool_call_id);
                let started_at = prev.and_then(|p| p.started_at);
                let measured = at.zip(started_at).map(|(end, start)| end - start);
                let run = ToolRun {
                    tool_name: tool_name.clone(),
                    args: Some(prev.and_then(|p| p.args.clone()).unwrap_or(Value::Null)),
                    status: if *is_error { ToolStatus::Error } else { ToolStatus::Done },
                    partial_result: None,
                    result: result.clone(),
                    started_at,
                    duration_ms: duration_ms.or(measured),
                };
                self.tools.insert(tool_call_id.clone(), run);
            }
            PiEvent::QueueUpdate { steering, follow_up } => {
                self.queue = Queue { steering: steering.clone(), follow_up: follow_up.clone() };
            }
            PiEvent::CompactionStart { reason } => {
                // A manual /compact is a fresh user action, so the previous run's error goes.
                if reason == "manual" {
                    self.run.last_error = None;
                }
                self.run.compaction = Some(Compaction { reason: reason.clone() });
            }
            PiEvent::CompactionEnd { error_message, aborted, will_retry } => {
                self.run.compaction = None;
                if let Some(error) = error_message
                    && !aborted
                    && !will_retry
                {
                    self.run.last_error = Some(error.clone());
                }
            }
            PiEvent::AutoRetryStart { attempt, max_attempts, delay_ms, error_message } => {
                self.run.retry = Some(Retry {
                    attempt: *attempt,
                    max_attempts: *max_attempts,
                    delay_ms: *delay_ms,
                    error_message: error_message.clone(),
                    started_at: at.unwrap_or(0.),
                });
            }
            PiEvent::AutoRetryEnd { success, final_error } => {
                self.run.retry = None;
                self.run.last_error =
                    (!success).then(|| final_error.clone().unwrap_or_else(|| "Retry failed".into()));
            }
            PiEvent::ThinkingLevelChanged { .. } | PiEvent::SessionInfoChanged { .. } | PiEvent::Unknown => {}
        }
    }

    fn reduce_message_update(&mut self, event: &AssistantEvent, at: Option<f64>) {
        use StreamingBlock::{Text, Thinking, ToolCall as Call};
        if matches!(event, AssistantEvent::Unknown) {
            return;
        }
        let streaming = self.streaming.get_or_insert_default();
        let blocks = &mut streaming.blocks;
        match event {
            AssistantEvent::TextStart { content_index } => {
                blocks.insert(
                    *content_index,
                    Text { text: String::new(), done: false, started_at: at, ended_at: None },
                );
            }
            AssistantEvent::ThinkingStart { content_index } => {
                blocks.insert(
                    *content_index,
                    Thinking { text: String::new(), done: false, started_at: at, ended_at: None },
                );
            }
            AssistantEvent::TextDelta { content_index, delta } => match blocks.get_mut(content_index) {
                Some(Text { text, done, ended_at, .. }) => {
                    if !delta.is_empty() {
                        text.push_str(delta);
                        *done = false;
                        *ended_at = None;
                    }
                }
                _ => {
                    blocks.insert(
                        *content_index,
                        Text { text: delta.clone(), done: false, started_at: at, ended_at: None },
                    );
                }
            },
            AssistantEvent::ThinkingDelta { content_index, delta } => match blocks.get_mut(content_index) {
                Some(Thinking { text, done, ended_at, .. }) => {
                    if !delta.is_empty() {
                        text.push_str(delta);
                        *done = false;
                        *ended_at = None;
                    }
                }
                _ => {
                    blocks.insert(
                        *content_index,
                        Thinking { text: delta.clone(), done: false, started_at: at, ended_at: None },
                    );
                }
            },
            AssistantEvent::TextEnd { content_index, content } => {
                let started_at = match blocks.get(content_index) {
                    Some(Text { started_at, .. }) => *started_at,
                    _ => None,
                };
                blocks.insert(
                    *content_index,
                    Text { text: content.clone(), done: true, started_at, ended_at: at },
                );
            }
            AssistantEvent::ThinkingEnd { content_index, content } => {
                let started_at = match blocks.get(content_index) {
                    Some(Thinking { started_at, .. }) => *started_at,
                    _ => None,
                };
                blocks.insert(
                    *content_index,
                    Thinking { text: content.clone(), done: true, started_at, ended_at: at },
                );
                if let (Some(timestamp), Some(start), Some(end)) = (streaming.timestamp, started_at, at) {
                    self.thinking_ms.insert(thinking_key(timestamp, *content_index), end - start);
                    while self.thinking_ms.len() > MAX_THINKING_DURATIONS {
                        self.thinking_ms.shift_remove_index(0);
                    }
                }
            }
            AssistantEvent::ToolcallStart { content_index, id, tool_name } => {
                blocks.insert(
                    *content_index,
                    Call {
                        id: id.clone(),
                        name: tool_name.clone(),
                        args_text: String::new(),
                        call: None,
                        started_at: at,
                        ended_at: None,
                    },
                );
            }
            AssistantEvent::ToolcallDelta { content_index, delta } => match blocks.get_mut(content_index) {
                Some(Call { args_text, .. }) => args_text.push_str(delta),
                _ => {
                    blocks.insert(
                        *content_index,
                        Call {
                            id: String::new(),
                            name: String::new(),
                            args_text: delta.clone(),
                            call: None,
                            started_at: at,
                            ended_at: None,
                        },
                    );
                }
            },
            AssistantEvent::ToolcallEnd { content_index, tool_call } => {
                let (streamed, started_at) = match blocks.get(content_index) {
                    Some(Call { args_text, started_at, .. }) => (args_text.clone(), *started_at),
                    _ => (String::new(), None),
                };
                let args_text = if streamed.is_empty() { tool_call.arguments.to_string() } else { streamed };
                blocks.insert(
                    *content_index,
                    Call {
                        id: tool_call.id.clone(),
                        name: tool_call.name.clone(),
                        args_text,
                        call: Some(tool_call.clone()),
                        started_at,
                        ended_at: at,
                    },
                );
            }
            AssistantEvent::Unknown => {}
        }
    }

    fn reduce_ui_request(&mut self, request: &Value, at: f64) {
        let text = |key: &str| text_of(request, key);
        let id = text("id").unwrap_or_default();
        match request.get("method").and_then(Value::as_str) {
            Some("select" | "confirm" | "input" | "editor") => {
                if self.dialogs.iter().any(|d| d.request.get("id").and_then(Value::as_str) == Some(&id)) {
                    return;
                }
                let timeout = request.get("timeout").and_then(Value::as_f64).filter(|t| *t > 0.);
                self.dialogs.push(PendingDialog {
                    request: request.clone(),
                    received_at: at,
                    expires_at: timeout.map(|t| at + t),
                });
            }
            Some("notify") => {
                self.notices.push(Notice {
                    id,
                    message: text("message").unwrap_or_default(),
                    kind: text("notifyType").unwrap_or_else(|| "info".into()),
                    at,
                });
                let excess = self.notices.len().saturating_sub(MAX_NOTICES);
                self.notices.drain(..excess);
            }
            Some("setStatus") => {
                let key = text("statusKey").unwrap_or_default();
                match text("statusText") {
                    Some(status) => {
                        self.statuses.insert(key, status);
                    }
                    None => {
                        self.statuses.shift_remove(&key);
                    }
                }
            }
            Some("setWidget") => {
                let key = text("widgetKey").unwrap_or_default();
                match request.get("widgetLines").and_then(Value::as_array) {
                    Some(lines) => {
                        let lines = lines.iter().filter_map(Value::as_str).map(str::to_owned).collect();
                        let placement = text("widgetPlacement").unwrap_or_else(|| "aboveEditor".into());
                        self.widgets.insert(key, Widget { lines, placement });
                    }
                    None => {
                        self.widgets.shift_remove(&key);
                    }
                }
            }
            Some("setTitle") => self.title = text("title"),
            Some("set_editor_text") => {
                let nonce = self.editor_text.as_ref().map_or(0, |e| e.nonce) + 1;
                self.editor_text = Some(EditorText { text: text("text").unwrap_or_default(), nonce });
            }
            _ => {}
        }
    }

    /// End of a run, or of the pi process: nothing is streaming, retrying or compacting.
    fn settle(&mut self) {
        let run = &self.run;
        if !run.active && run.compaction.is_none() && run.retry.is_none() && self.streaming.is_none() {
            return;
        }
        self.streaming = None;
        self.run = LiveRun { last_error: self.run.last_error.take(), ..Default::default() };
    }

    /// Drops what the new entries replace: they are in the transcript now.
    fn commit_entries(&mut self, entries: &[Entry]) {
        let mut results = HashSet::new();
        let mut commands = HashSet::new();
        for entry in entries {
            match &entry.body {
                EntryBody::Message { message: Message::ToolResult { tool_call_id, .. } } => {
                    results.insert(tool_call_id.as_str());
                }
                EntryBody::Message { message: Message::BashExecution { command, .. } } => {
                    commands.insert(command.as_str());
                }
                _ => {}
            }
        }
        self.pending_user = None;
        self.tools.retain(|id, _| !results.contains(id.as_str()));
        self.curator.retain(|id, _| !results.contains(id.as_str()));
        if !commands.is_empty() {
            self.bash.retain(|_, run| {
                run.done.is_none() || !(run.command.is_empty() || commands.contains(run.command.as_str()))
            });
        }
    }

    /// Drops settled state of a transcript being replaced or a branch being left.
    fn drop_settled(&mut self) {
        if !self.run.active {
            self.run.last_error = None;
        }
        self.tools.retain(|_, run| run.status == ToolStatus::Running);
        let tools = &self.tools;
        self.curator.retain(|id, _| tools.contains_key(id));
        self.bash.retain(|_, run| run.done.is_none());
    }
}
