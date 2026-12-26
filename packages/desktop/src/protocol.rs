//! The parts of `packages/protocol` this client reads. Unknown event, entry and block types decode
//! to an `Unknown`/`Other` variant, so a newer server doesn't break the stream.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use jiff::Timestamp;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::live::LiveState;
use crate::tool_result::{ImageData, ToolPayload, custom_details};

/// Keeps an explicit JSON `null` as `Some(Value::Null)`, which an `Option` alone reads as `None`.
pub fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Arc<Value>>, D::Error> {
    Arc::deserialize(d).map(Some)
}

/// The time an ISO 8601 text says, in epoch ms; 0 when it can't be read.
pub fn epoch_ms_of(iso: &str) -> i64 {
    iso.parse::<Timestamp>().map_or(0, Timestamp::as_millisecond)
}

fn epoch_ms<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    let time = Value::deserialize(d)?;
    Ok(time.as_str().map_or(0, epoch_ms_of))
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
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct RepoLayout {
    /// The folder holding the checkouts, or the main checkout itself.
    pub repo: String,
    /// `container`, `main` or `worktree`.
    pub role: String,
    /// The main checkout.
    pub main: String,
    /// The folder where new worktrees go.
    pub worktrees: String,
    /// The folder is gone.
    pub missing: bool,
}

/// The repositories pinned in the sidebar and the groups collapsed there, the same for every client.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct SidebarView {
    /// `RepoLayout::repo` of each.
    pub pinned: Vec<String>,
    /// The folders, or `RepoLayout::repo` of repositories.
    pub collapsed: Vec<String>,
    /// The main checkout of each pinned repository that has one.
    pub mains: HashMap<String, String>,
}

/// Changes to a `SidebarView`: by path, whether it is pinned or collapsed from here on. The others stay.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SidebarPatch {
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub pinned: BTreeMap<String, bool>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub collapsed: BTreeMap<String, bool>,
}

impl SidebarPatch {
    pub fn pin(repo: &str, pinned: bool) -> Self {
        Self { pinned: BTreeMap::from([(repo.to_owned(), pinned)]), ..Self::default() }
    }

    pub fn collapse(path: &str, collapsed: bool) -> Self {
        Self { collapsed: BTreeMap::from([(path.to_owned(), collapsed)]), ..Self::default() }
    }

    pub fn is_empty(&self) -> bool {
        self.pinned.is_empty() && self.collapsed.is_empty()
    }

    /// Adds the changes of `later`, which win over these.
    pub fn merge(&mut self, later: Self) {
        self.pinned.extend(later.pinned);
        self.collapsed.extend(later.collapsed);
    }
}

impl SidebarView {
    pub fn apply(&mut self, patch: &SidebarPatch) {
        for (paths, flags) in [(&mut self.pinned, &patch.pinned), (&mut self.collapsed, &patch.collapsed)] {
            for (path, on) in flags {
                let at = paths.iter().position(|other| other == path);
                match (at, on) {
                    (None, true) => paths.push(path.clone()),
                    (Some(at), false) => drop(paths.remove(at)),
                    _ => {}
                }
            }
        }
    }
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

/// What going to another entry of the session's tree did.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Navigated {
    /// The leaf is where it was.
    pub cancelled: bool,
    #[serde(default)]
    pub leaf_id: Option<String>,
    /// The `seq` of the last event of the navigation: the session shows where it led once it has that one.
    /// None from an older server.
    #[serde(default)]
    pub seq: Option<u64>,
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
    /// Its repository on GitHub, as `owner/name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
}

/// What is known of a folder's git status.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(from = "Option<GitStatus>")]
pub enum Git {
    /// Not read yet, or its reads fail: nothing says that the folder is outside a repository.
    #[default]
    Unread,
    NoRepository,
    Repository(GitStatus),
}

impl From<Option<GitStatus>> for Git {
    fn from(status: Option<GitStatus>) -> Self {
        status.map_or(Self::NoRepository, Self::Repository)
    }
}

impl Git {
    pub fn status(&self) -> Option<&GitStatus> {
        match self {
            Self::Repository(status) => Some(status),
            Self::Unread | Self::NoRepository => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum PrState {
    Open,
    Closed,
    Merged,
}

/// A pull request open in a conversation, pinned to two commits.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PrAttachment {
    /// The `owner/name` of the folder's `origin` on GitHub.
    pub repo: String,
    pub number: u32,
    pub title: String,
    /// The description, in Markdown, as of the pinned commits.
    pub body: String,
    pub url: String,
    pub state: PrState,
    pub base_ref_name: String,
    pub head_ref_name: String,
    /// The old side of its diff.
    pub base_sha: String,
    /// The new side of its diff.
    pub head_sha: String,
    /// Its head on `origin` when that was last looked at.
    pub remote_head_sha: String,
}

impl PrAttachment {
    /// Whether it has commits that its diff doesn't.
    pub fn is_outdated(&self) -> bool {
        self.remote_head_sha != self.head_sha
    }
}

/// The open pull requests by session file, in the order of their tabs.
pub type PrAttachments = HashMap<String, Vec<PrAttachment>>;

/// What changed in a folder, or between two commits.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitDiff {
    pub files: Vec<FileDiff>,
    /// The commit on the old side, shortened; None in a repository without commits.
    pub old_rev: Option<String>,
    /// The commit on the new side, shortened; None when that is the folder as it is on disk.
    pub new_rev: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum FileStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
    Untracked,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FileDiff {
    /// From the conversation's folder, as every path of the review.
    pub path: String,
    /// Before it was renamed.
    pub old_path: Option<String>,
    pub status: FileStatus,
    /// None when it is binary or too large, and for a repository within this one.
    pub patch: Option<Arc<str>>,
    pub binary: bool,
    pub too_large: bool,
    /// The new side is a commit, and the file on disk differs from it.
    #[serde(default)]
    pub worktree_changed: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitBranches {
    /// Local ones and those of `origin`, each once, with the latest commit first.
    pub branches: Vec<String>,
    pub default_branch: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileContent {
    pub path: String,
    /// The commit it was read from, as asked; None for the file on disk.
    pub rev: Option<String>,
    /// None when it is binary or too large.
    pub content: Option<Arc<str>>,
    pub binary: bool,
    pub too_large: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Transcript {
    /// Shared with the turns made of them (`turns`).
    pub entries: Vec<Arc<Entry>>,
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
    #[serde(default)]
    pub git_status: Git,
    pub seq: u64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub parent_id: Option<String>,
    /// When it was made, in epoch ms; 0 when that can't be read.
    #[serde(rename = "timestamp", default, deserialize_with = "epoch_ms")]
    pub at: i64,
    #[serde(flatten)]
    pub body: EntryBody,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum EntryBody {
    Message {
        message: Message,
    },
    CustomMessage(CustomMessage),
    Compaction {
        #[serde(default)]
        summary: Arc<str>,
        #[serde(default)]
        tokens_before: f64,
    },
    BranchSummary {
        #[serde(default)]
        summary: Arc<str>,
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
        timestamp: Option<f64>,
    },
    Assistant(AssistantMessage),
    ToolResult(ToolResult),
    BashExecution(BashExecution),
    Custom(CustomMessage),
    CompactionSummary {
        #[serde(default)]
        summary: Arc<str>,
        #[serde(default)]
        tokens_before: f64,
    },
    BranchSummary {
        #[serde(default)]
        summary: Arc<str>,
    },
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(from = "RawToolResult")]
pub struct ToolResult {
    pub tool_call_id: Arc<str>,
    pub tool_name: String,
    pub payload: Arc<ToolPayload>,
    pub is_error: bool,
    pub duration_ms: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawToolResult {
    tool_call_id: Arc<str>,
    #[serde(default)]
    tool_name: String,
    #[serde(default)]
    content: Content,
    #[serde(default)]
    details: Value,
    #[serde(default)]
    is_error: bool,
    duration_ms: Option<f64>,
}

impl From<RawToolResult> for ToolResult {
    fn from(raw: RawToolResult) -> Self {
        Self {
            payload: Arc::new(ToolPayload::new(&raw.tool_name, raw.content, &raw.details)),
            tool_call_id: raw.tool_call_id,
            tool_name: raw.tool_name,
            is_error: raw.is_error,
            duration_ms: raw.duration_ms,
        }
    }
}

/// A `!` or `!!` command.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BashExecution {
    pub command: Arc<str>,
    pub output: Arc<str>,
    pub exit_code: Option<i64>,
    pub cancelled: bool,
    pub truncated: bool,
    pub full_output_path: Option<String>,
    pub exclude_from_context: bool,
}

/// What an extension adds to the conversation.
#[derive(Clone, Debug, Deserialize)]
#[serde(from = "RawCustomMessage")]
pub struct CustomMessage {
    pub custom_type: Arc<str>,
    /// Empty unless the transcript shows it.
    pub content: Content,
    /// What is kept of them (`custom_details`).
    pub details: Value,
    /// Whether the transcript shows it.
    pub display: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCustomMessage {
    custom_type: Arc<str>,
    #[serde(default)]
    content: Content,
    #[serde(default)]
    details: Value,
    #[serde(default)]
    display: bool,
}

impl From<RawCustomMessage> for CustomMessage {
    fn from(raw: RawCustomMessage) -> Self {
        Self {
            details: custom_details(&raw.custom_type, &raw.details),
            content: if raw.display { raw.content } else { Content::default() },
            custom_type: raw.custom_type,
            display: raw.display,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AssistantMessage {
    pub content: Content,
    pub timestamp: Option<f64>,
    pub duration_ms: Option<f64>,
    /// Of its usage, in dollars.
    #[serde(rename = "usage", deserialize_with = "total_cost")]
    pub cost: f64,
    pub stop_reason: Option<String>,
    pub error_message: Option<String>,
}

fn total_cost<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    let usage = Value::deserialize(d)?;
    Ok(usage.pointer("/cost/total").and_then(Value::as_f64).unwrap_or(0.))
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

#[derive(Clone, Debug, Default)]
pub struct Content(pub Vec<Block>);

impl Content {
    /// Its texts, a line each. One alone is shared, not copied.
    pub fn text(&self) -> Arc<str> {
        let mut texts = self.0.iter().filter_map(|block| match block {
            Block::Text { text } => Some(text),
            _ => None,
        });
        match (texts.next(), texts.next()) {
            (None, _) => Arc::default(),
            (Some(text), None) => text.clone(),
            (Some(first), Some(second)) => {
                let texts: Vec<&str> = [first, second].into_iter().chain(texts).map(|text| &**text).collect();
                texts.join("\n").into()
            }
        }
    }

    pub fn images(&self) -> impl Iterator<Item = &ImageData> {
        self.0.iter().filter_map(|block| match block {
            Block::Image(image) => Some(image),
            _ => None,
        })
    }
}

impl<'de> Deserialize<'de> for Content {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Text(Arc<str>),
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

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Block {
    Text {
        text: Arc<str>,
    },
    Thinking {
        #[serde(default)]
        thinking: Arc<str>,
        #[serde(default)]
        redacted: bool,
    },
    ToolCall {
        id: Arc<str>,
        name: Arc<str>,
        #[serde(default)]
        arguments: Arc<Value>,
    },
    Image(ImageData),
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
        #[serde(default)]
        sidebar: SidebarView,
        #[serde(default)]
        prs: PrAttachments,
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
    Sidebar {
        sidebar: SidebarView,
    },
    Prs {
        prs: PrAttachments,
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
        entries: Vec<Arc<Entry>>,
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
        status: Git,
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
        args: Option<Arc<Value>>,
    },
    ToolExecutionUpdate {
        tool_call_id: String,
        tool_name: String,
        #[serde(default, deserialize_with = "present")]
        args: Option<Arc<Value>>,
        #[serde(default, deserialize_with = "present")]
        partial_result: Option<Arc<Value>>,
    },
    ToolExecutionEnd {
        tool_call_id: String,
        tool_name: String,
        #[serde(default)]
        is_error: bool,
        #[serde(default, deserialize_with = "present")]
        result: Option<Arc<Value>>,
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
    pub arguments: Arc<Value>,
    #[serde(flatten)]
    pub rest: serde_json::Map<String, Value>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_git_status_not_read_yet_is_not_one_outside_a_repository() {
        let read = |fields: Value| {
            let mut snapshot = json!({ "agent": {}, "transcript": {}, "live": {}, "seq": 1 });
            snapshot.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
            serde_json::from_value::<Snapshot>(snapshot).unwrap().git_status
        };
        assert!(matches!(read(json!({})), Git::Unread));
        assert!(matches!(read(json!({ "gitStatus": null })), Git::NoRepository));
        let status = json!({ "gitStatus": { "branch": "main", "dirty": true } });
        assert!(read(status).status().is_some_and(|status| status.dirty));
    }

    #[test]
    fn a_baseline_without_pull_requests_and_sidebar_is_read() {
        let baseline = json!({ "type": "baseline", "agents": [], "sessions": [], "branches": {} });
        let frame = serde_json::from_value(baseline).unwrap();
        let StreamFrame::Baseline { prs, sidebar, .. } = frame else { panic!("a baseline") };
        assert!(prs.is_empty() && sidebar == SidebarView::default());
    }

    #[test]
    fn a_patch_of_the_sidebar_changes_the_paths_it_has() {
        let mut sidebar =
            SidebarView { pinned: vec!["/a".into()], collapsed: vec!["/b".into()], ..Default::default() };
        let mut patch = SidebarPatch::pin("/c", true);
        patch.merge(SidebarPatch::pin("/a", true));
        patch.merge(SidebarPatch::collapse("/b", true));
        patch.merge(SidebarPatch::collapse("/b", false));
        sidebar.apply(&patch);
        assert_eq!(sidebar.pinned, ["/a", "/c"]);
        assert!(sidebar.collapsed.is_empty());
        assert_eq!(json!(SidebarPatch::pin("/c", false)), json!({ "pinned": { "/c": false } }));
    }

    #[test]
    fn an_entry_has_its_time() {
        let at = |time: Value| {
            let entry = json!({ "type": "label", "id": "a", "parentId": null, "timestamp": time });
            serde_json::from_value::<Entry>(entry).unwrap().at
        };
        assert_eq!(at(json!("1970-01-01T00:00:01.500Z")), 1500);
        assert_eq!([json!("yesterday"), json!(null), json!(5)].map(at), [0; 3]);
    }
}
