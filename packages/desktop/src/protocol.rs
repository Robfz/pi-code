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
    /// While `awaiting_trust`.
    pub trust_prompt: Option<TrustPrompt>,
    /// Once `exited`, like `stderr_tail`.
    pub exit_code: Option<i32>,
    pub stderr_tail: Vec<String>,
    pub session_file: Option<String>,
    pub session_id: Option<String>,
    pub session_name: Option<String>,
    pub is_streaming: bool,
    pub attention: String,
    pub started_at: String,
    pub layout: Option<RepoLayout>,
}

/// The project whose resources pi asks to trust.
#[derive(Clone, Debug, Deserialize)]
pub struct TrustPrompt {
    pub cwd: String,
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
    /// Has thinking levels.
    pub reasoning: bool,
    /// The kinds of content it takes: `text`, `image`.
    pub input: Vec<String>,
}

/// A user message a session can be forked from.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForkMessage {
    pub entry_id: String,
    pub text: String,
}

/// What a `fork` did, unless an extension cancelled it.
#[derive(Clone, Debug, Deserialize)]
pub struct ForkResult {
    pub cancelled: bool,
    /// The message forked from, which the new session doesn't have.
    #[serde(default)]
    pub text: String,
}

/// A command pi runs when a prompt starts with it.
#[derive(Clone, Debug, Deserialize)]
pub struct SlashCommand {
    pub name: String,
    pub description: Option<String>,
    /// `extension`, `skill` or `prompt` (a template).
    pub source: String,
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

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SessionStats {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_file: Option<String>,
    pub session_id: String,
    pub user_messages: u64,
    pub assistant_messages: u64,
    pub tool_calls: u64,
    pub tool_results: u64,
    pub total_messages: u64,
    pub tokens: TokenUsage,
    /// In dollars.
    pub cost: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_usage: Option<ContextUsage>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TokenUsage {
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub cache_write: f64,
    pub total: f64,
}

/// `tokens` and `percent` are unknown right after a compaction.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextUsage {
    pub tokens: Option<f64>,
    pub context_window: f64,
    pub percent: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct GitStatus {
    pub branch: Option<String>,
    pub dirty: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Transcript {
    pub entries: Vec<Entry>,
    pub leaf_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub agent: AgentInfo,
    pub state: Option<SessionState>,
    pub transcript: Transcript,
    pub live: LiveState,
    pub stats: Option<SessionStats>,
    /// None outside a git work tree, and until it is first read.
    pub git_status: Option<GitStatus>,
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
        tool_name: String,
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
        #[serde(default)]
        exclude_from_context: bool,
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

/// The parts of a tool result's `details` that are shown.
#[derive(Clone, Debug, Default)]
pub struct Details {
    /// Of an `edit`.
    pub patch: Option<String>,
    /// Of a `spawn`.
    pub subagent_cost: f64,
}

/// What the subagents in a tool result's `details` cost so far.
pub fn subagent_cost(details: &Value) -> f64 {
    let results = details.get("results").and_then(Value::as_array);
    let cost = |result: &Value| result.pointer("/usage/cost").and_then(Value::as_f64);
    // Not `sum`, which starts from -0.
    results.into_iter().flatten().filter_map(cost).fold(0., |total, cost| total + cost)
}

impl<'de> Deserialize<'de> for Details {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let details = Value::deserialize(d)?;
        let patch = details.get("patch").and_then(Value::as_str).map(str::to_owned);
        Ok(Self { patch, subagent_cost: subagent_cost(&details) })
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
    Stats {
        stats: SessionStats,
    },
    GitStatus {
        status: Option<GitStatus>,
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
