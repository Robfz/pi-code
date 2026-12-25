//! The parts of `packages/protocol` this client reads. Unknown event, entry and block types decode
//! to an `Unknown`/`Other` variant, so a newer server doesn't break the stream.

use std::collections::HashMap;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::live::LiveState;

/// Keeps an explicit JSON `null` as `Some(Value::Null)`, which `Option<Value>` alone reads as `None`.
pub fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentInfo {
    pub id: String,
    pub cwd: String,
    pub status: String,
    pub session_file: Option<String>,
    pub session_id: Option<String>,
    pub session_name: Option<String>,
    pub is_streaming: bool,
    pub attention: String,
    pub started_at: String,
    pub layout: Option<RepoLayout>,
}

/// Where a folder sits in a repo with worktrees.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RepoLayout {
    /// The folder holding the checkouts, or the main checkout itself.
    pub repo: String,
    /// `container`, `main` or `worktree`.
    pub role: String,
    /// The folder is gone.
    pub missing: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    pub file: String,
    pub cwd: String,
    pub name: Option<String>,
    pub first_message: Option<String>,
    pub created_at: String,
    pub last_prompt_at: Option<String>,
    /// The agent that has the session open. The stream's sessions leave it out: match agents by
    /// `session_file` there.
    pub owned_by: Option<String>,
    pub layout: Option<RepoLayout>,
    /// The folder is gone.
    #[serde(default)]
    pub missing: bool,
}

/// A folder with sessions.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSummary {
    pub cwd: String,
    pub session_count: u32,
    pub created_at: String,
    pub last_prompt_at: Option<String>,
    pub is_git_repo: bool,
    pub layout: Option<RepoLayout>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirSuggestion {
    pub path: String,
    pub is_git_repo: bool,
    pub has_sessions: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Model {
    pub id: String,
    pub provider: String,
    pub name: Option<String>,
}

/// What a `compact` command did.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactionResult {
    pub summary: String,
    pub tokens_before: f64,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SessionState {
    pub model: Option<Model>,
    pub thinking_level: Option<String>,
    pub session_file: Option<String>,
    pub session_id: Option<String>,
    pub session_name: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Transcript {
    pub entries: Vec<Entry>,
    pub leaf_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Snapshot {
    pub agent: AgentInfo,
    pub state: Option<SessionState>,
    pub transcript: Transcript,
    pub live: LiveState,
    pub seq: u64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub parent_id: Option<String>,
    #[serde(flatten)]
    pub body: EntryBody,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum EntryBody {
    Message {
        message: Message,
    },
    CustomMessage {
        custom_type: String,
        #[serde(default)]
        content: Content,
        #[serde(default)]
        display: bool,
    },
    Compaction {
        #[serde(default)]
        summary: String,
        #[serde(default)]
        tokens_before: f64,
    },
    BranchSummary {
        #[serde(default)]
        summary: String,
    },
    ModelChange {
        provider: String,
        model_id: String,
    },
    ThinkingLevelChange {
        thinking_level: String,
    },
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "role", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Message {
    User {
        #[serde(default)]
        content: Content,
    },
    Assistant(AssistantMessage),
    ToolResult {
        tool_call_id: String,
        #[serde(default)]
        content: Content,
        #[serde(default)]
        details: Details,
        #[serde(default)]
        is_error: bool,
        duration_ms: Option<f64>,
    },
    BashExecution {
        command: String,
        #[serde(default)]
        output: String,
        exit_code: Option<i64>,
    },
    Custom {
        custom_type: String,
        #[serde(default)]
        content: Content,
        #[serde(default)]
        display: bool,
    },
    CompactionSummary {
        #[serde(default)]
        summary: String,
        #[serde(default)]
        tokens_before: f64,
    },
    BranchSummary {
        #[serde(default)]
        summary: String,
    },
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AssistantMessage {
    pub content: Content,
    pub timestamp: Option<f64>,
    pub stop_reason: Option<String>,
    pub error_message: Option<String>,
}

impl AssistantMessage {
    /// pi reports an abort during a running tool as an error saying "operation was aborted".
    pub fn effective_stop_reason(&self) -> &str {
        let reason = self.stop_reason.as_deref().unwrap_or("");
        let aborted =
            self.error_message.as_ref().is_some_and(|m| m.to_lowercase().contains("operation was aborted"));
        if reason == "error" && aborted { "aborted" } else { reason }
    }
}

/// The one part of a tool result's `details` that is shown: the patch of an `edit`.
#[derive(Clone, Debug, Default)]
pub struct Details {
    pub patch: Option<String>,
}

impl<'de> Deserialize<'de> for Details {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let patch = Value::deserialize(d)?.get("patch").and_then(Value::as_str).map(str::to_owned);
        Ok(Self { patch })
    }
}

#[derive(Clone, Debug, Default)]
pub struct Content(pub Vec<Block>);

impl Content {
    pub fn text(&self) -> String {
        let texts: Vec<&str> = self
            .0
            .iter()
            .filter_map(|b| match b {
                Block::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        texts.join("\n")
    }

    pub fn images(&self) -> usize {
        self.0.iter().filter(|b| matches!(b, Block::Image)).count()
    }
}

impl<'de> Deserialize<'de> for Content {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Text(String),
            Blocks(Vec<Block>),
            Null(()),
        }
        Ok(match Raw::deserialize(d)? {
            Raw::Text(text) => Self(vec![Block::Text { text }]),
            Raw::Blocks(blocks) => Self(blocks),
            Raw::Null(()) => Self::default(),
        })
    }
}

/// Image data isn't kept: this client shows a placeholder.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Block {
    Text {
        text: String,
    },
    Thinking {
        #[serde(default)]
        thinking: String,
        #[serde(default)]
        redacted: bool,
    },
    ToolCall {
        id: String,
        name: String,
        #[serde(default)]
        arguments: Value,
    },
    Image,
    #[serde(other)]
    Other,
}

// ---------------------------------------------------------------------------
// Events

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum StreamFrame {
    Baseline {
        agents: Vec<AgentInfo>,
        sessions: Vec<SessionSummary>,
        branches: HashMap<String, String>,
    },
    Event {
        agent_id: String,
        seq: u64,
        event: ServerEvent,
    },
    Resync {
        agent_id: String,
    },
    Agent {
        agent: AgentInfo,
    },
    AgentClosed {
        agent_id: String,
    },
    Catalog {
        sessions: Vec<SessionSummary>,
    },
    Branch {
        cwd: String,
        branch: Option<String>,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum ServerEvent {
    Pi {
        event: PiEvent,
        received_at: Option<f64>,
    },
    UiRequest {
        request: Value,
        received_at: f64,
    },
    UiResolved {
        id: String,
    },
    EntriesAppended {
        entries: Vec<Entry>,
        leaf_id: Option<String>,
    },
    TranscriptReset {
        transcript: Transcript,
        state: SessionState,
    },
    State {
        state: SessionState,
    },
    Curator {
        tool_call_id: String,
        url: String,
    },
    BashOutput {
        id: String,
        delta: String,
        command: Option<String>,
        exclude_from_context: Option<bool>,
    },
    BashDone {
        id: String,
        result: Value,
        command: Option<String>,
        exclude_from_context: Option<bool>,
    },
    LiveReset,
    AgentStatus {
        agent: AgentInfo,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum PiEvent {
    AgentStart,
    AgentSettled,
    MessageStart {
        message: Value,
    },
    MessageEnd {
        message: Value,
    },
    MessageUpdate {
        assistant_message_event: AssistantEvent,
    },
    ToolExecutionStart {
        tool_call_id: String,
        tool_name: String,
        #[serde(default, deserialize_with = "present")]
        args: Option<Value>,
    },
    ToolExecutionUpdate {
        tool_call_id: String,
        tool_name: String,
        #[serde(default, deserialize_with = "present")]
        args: Option<Value>,
        #[serde(default, deserialize_with = "present")]
        partial_result: Option<Value>,
    },
    ToolExecutionEnd {
        tool_call_id: String,
        tool_name: String,
        #[serde(default)]
        is_error: bool,
        #[serde(default, deserialize_with = "present")]
        result: Option<Value>,
        duration_ms: Option<f64>,
    },
    QueueUpdate {
        steering: Vec<String>,
        follow_up: Vec<String>,
    },
    CompactionStart {
        reason: String,
    },
    CompactionEnd {
        error_message: Option<String>,
        #[serde(default)]
        aborted: bool,
        #[serde(default)]
        will_retry: bool,
    },
    AutoRetryStart {
        attempt: f64,
        max_attempts: f64,
        delay_ms: f64,
        error_message: String,
    },
    AutoRetryEnd {
        success: bool,
        final_error: Option<String>,
    },
    ThinkingLevelChanged {
        level: String,
    },
    SessionInfoChanged {
        name: Option<String>,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum AssistantEvent {
    TextStart {
        content_index: u32,
    },
    TextDelta {
        content_index: u32,
        delta: String,
    },
    TextEnd {
        content_index: u32,
        content: String,
    },
    ThinkingStart {
        content_index: u32,
    },
    ThinkingDelta {
        content_index: u32,
        delta: String,
    },
    ThinkingEnd {
        content_index: u32,
        content: String,
    },
    ToolcallStart {
        content_index: u32,
        id: String,
        tool_name: String,
    },
    ToolcallDelta {
        content_index: u32,
        delta: String,
    },
    ToolcallEnd {
        content_index: u32,
        tool_call: ToolCall,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub arguments: Value,
    #[serde(flatten)]
    pub rest: serde_json::Map<String, Value>,
}
