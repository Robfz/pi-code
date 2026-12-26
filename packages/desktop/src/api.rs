//! The server's request/response routes: a port of the parts of `packages/web/src/lib/api.ts` this
//! client uses. Every request runs on its own thread, from the moment its method is called.

use std::error::Error as _;
use std::fmt;
use std::io::{self, Read as _};
use std::pin::Pin;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::json;
use crate::live::Queue;
use crate::log;
use crate::protocol::{
    AgentInfo, CompactionResult, DirSuggestion, FileContent, ForkMessage, ForkResult, GitBranches, GitDiff,
    Model, Navigated, PrAttachment, ProjectSummary, SessionStats, SessionSummary, SidebarPatch, SidebarView,
    SlashCommand, Snapshot,
};

/// The most bytes a pi command may take: images are sent in it.
pub const RPC_BODY_LIMIT: usize = 25 * 1024 * 1024;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const GET_TIMEOUT: Duration = Duration::from_secs(30);
/// The most that is set aside for a body on the word of its headers.
const MAX_CAPACITY: usize = 64 << 20;

/// JavaScript's `encodeURIComponent`.
const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

#[derive(Clone, Debug, PartialEq)]
pub enum ApiError {
    /// The server refused. `code` is the contract's error code (`http_<status>` when the response has
    /// none) and `details` the other fields of the error, such as `main` of `container_folder`.
    Response { status: u16, code: String, message: String, details: Map<String, Value> },
    /// No answer: the server can't be reached, or the connection was lost.
    Network(String),
    /// A successful response this client can't read. `message` can quote it, unlike `kind`.
    Decode { message: String, kind: String },
}

impl ApiError {
    /// The contract's error code, when the server answered with one.
    pub fn code(&self) -> Option<&str> {
        match self {
            Self::Response { code, .. } => Some(code),
            Self::Network(_) | Self::Decode { .. } => None,
        }
    }

    /// A field that errors with this code have besides, as `main` of `container_folder`: the checkout to
    /// start conversations in.
    pub fn detail(&self, name: &str) -> Option<&str> {
        match self {
            Self::Response { details, .. } => details.get(name)?.as_str(),
            Self::Network(_) | Self::Decode { .. } => None,
        }
    }

    /// Whether the server says something of what it was asked for, such as that there is none, rather than
    /// that it couldn't be reached or couldn't find out: what was read before may still hold then.
    pub fn is_answer(&self) -> bool {
        matches!(self, Self::Response { status, .. } if *status < 500)
    }

    /// What to log: nothing of what was sent or received.
    pub(crate) fn kind(&self) -> String {
        match self {
            Self::Response { status, code, .. } => format!("{status} {code}"),
            Self::Network(kind) | Self::Decode { kind, .. } => kind.clone(),
        }
    }

    fn from_response(status: u16, response: ureq::Response) -> Self {
        #[derive(Deserialize)]
        struct Envelope {
            error: Body,
        }
        #[derive(Deserialize)]
        struct Body {
            code: String,
            message: String,
            #[serde(flatten)]
            details: Map<String, Value>,
        }
        let reason = response.status_text().to_owned();
        match read_body(response).ok().and_then(|mut body| json::decode(&mut body).ok()) {
            Some(Envelope { error: Body { code, message, details } }) => {
                Self::Response { status, code, message, details }
            }
            None => Self::Response {
                status,
                code: format!("http_{status}"),
                message: if reason.is_empty() { "Request failed".into() } else { reason },
                details: Map::new(),
            },
        }
    }
}

/// The message to show the user.
impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Response { message, .. } => f.write_str(message),
            Self::Network(_) => f.write_str("Can't reach the Pi Code server."),
            Self::Decode { message, .. } => write!(f, "Unexpected response from the server: {message}"),
        }
    }
}

impl std::error::Error for ApiError {}

impl From<ureq::Error> for ApiError {
    fn from(error: ureq::Error) -> Self {
        match error {
            ureq::Error::Status(status, response) => Self::from_response(status, response),
            ureq::Error::Transport(error) => {
                let cause = error.source().and_then(|cause| cause.downcast_ref::<io::Error>());
                let cause = cause.map(|cause| format!(": {}", cause.kind())).unwrap_or_default();
                Self::Network(format!("{}{cause}", error.kind()))
            }
        }
    }
}

/// A request's result. Dropping it doesn't cancel the request.
pub type Pending<T> = Pin<Box<dyn Future<Output = Result<T, ApiError>> + Send>>;

/// An image attached to a message.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename = "image", rename_all = "camelCase")]
pub struct Image {
    /// Base64.
    pub data: String,
    pub mime_type: String,
}

/// How a prompt sent during a run is queued.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StreamingBehavior {
    Steer,
    FollowUp,
}

/// The answer to an extension's dialog.
#[derive(Clone, Debug)]
pub enum DialogAnswer {
    Value(String),
    Confirmed(bool),
    Cancelled,
}

/// The diffs of a conversation's folder.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum DiffOf {
    /// What isn't committed, new files included.
    Uncommitted,
    /// What the branch changed since it left `base`, and with `uncommitted` what isn't committed.
    Branch { base: String, uncommitted: bool },
    /// The open pull request with this number, between its pinned commits.
    Pr(u32),
}

/// Stands for the content of an answer, to ask later whether it is still the same.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Etag(String);

/// The answer to a request that said which one it had.
#[derive(Debug)]
pub enum Revalidated<T> {
    /// It is still the same. Nothing was sent, and nothing needs to be drawn again.
    Unchanged,
    /// `etag` goes with the next request of the same kind.
    Changed { value: T, etag: Option<Etag> },
}

#[derive(Clone)]
pub struct Api {
    base: Arc<str>,
}

fn encode(component: &str) -> impl fmt::Display {
    utf8_percent_encode(component, COMPONENT)
}

fn agent_path(agent: &str, suffix: &str) -> String {
    format!("/api/agents/{}{suffix}", encode(agent))
}

fn pr_path(agent: &str, number: u32, suffix: &str) -> String {
    agent_path(agent, &format!("/prs/{number}{suffix}"))
}

fn message_command(kind: &str, message: &str, images: &[Image]) -> Value {
    let mut command = json!({ "type": kind, "message": message });
    if !images.is_empty() {
        command["images"] = json!(images);
    }
    command
}

fn read_body(response: ureq::Response) -> io::Result<Vec<u8>> {
    // Of its size from the start: macOS keeps the blocks that a growing one leaves, each of megabytes.
    let length = response.header("Content-Length").and_then(|length| length.parse().ok());
    let mut body = Vec::with_capacity(length.unwrap_or(0).min(MAX_CAPACITY));
    response.into_reader().read_to_end(&mut body)?;
    Ok(body)
}

fn decode<T: DeserializeOwned>(response: ureq::Response) -> Result<T, ApiError> {
    let mut body = read_body(response).map_err(|error| ApiError::Network(error.kind().to_string()))?;
    json::decode(&mut body)
        .map_err(|error| ApiError::Decode { message: error.to_string(), kind: json::describe(&error) })
}

fn ignore_body(_: ureq::Response) -> Result<(), ApiError> {
    Ok(())
}

fn agent(response: ureq::Response) -> Result<AgentInfo, ApiError> {
    #[derive(Deserialize)]
    struct Body {
        agent: AgentInfo,
    }
    decode::<Body>(response).map(|body| body.agent)
}

fn pr(response: ureq::Response) -> Result<PrAttachment, ApiError> {
    #[derive(Deserialize)]
    struct Body {
        pr: PrAttachment,
    }
    decode::<Body>(response).map(|body| body.pr)
}

fn sessions(response: ureq::Response) -> Result<Vec<SessionSummary>, ApiError> {
    #[derive(Deserialize)]
    struct Body {
        sessions: Vec<SessionSummary>,
    }
    decode::<Body>(response).map(|body| body.sessions)
}

/// Whether an extension cancelled a command that replaces the session.
fn cancelled(response: ureq::Response) -> Result<bool, ApiError> {
    #[derive(Deserialize)]
    struct Data {
        cancelled: bool,
    }
    data::<Data>(response).map(|data| data.cancelled)
}

fn revalidated<T: DeserializeOwned>(response: ureq::Response) -> Result<Revalidated<T>, ApiError> {
    if response.status() == 304 {
        return Ok(Revalidated::Unchanged);
    }
    let etag = response.header("ETag").map(|etag| Etag(etag.to_owned()));
    Ok(Revalidated::Changed { value: decode(response)?, etag })
}

/// Runs a request on its own thread.
fn start<T: Send + 'static>(request: impl FnOnce() -> Result<T, ApiError> + Send + 'static) -> Pending<T> {
    let (sender, receiver) = async_channel::bounded(1);
    thread::spawn(move || {
        // Fails when nobody awaits the result.
        let _ = sender.send_blocking(request());
    });
    Box::pin(async move { receiver.recv().await.expect("the request's thread sends a result") })
}

/// pi's response `data`.
fn data<T: DeserializeOwned>(response: ureq::Response) -> Result<T, ApiError> {
    #[derive(Deserialize)]
    struct Body<T> {
        data: T,
    }
    decode::<Body<T>>(response).map(|body| body.data)
}

impl Api {
    pub fn new(base: &str) -> Self {
        Self { base: base.trim_end_matches('/').into() }
    }

    /// The server's origin.
    pub fn base(&self) -> &str {
        &self.base
    }

    /// The version of the pi that the server runs.
    pub fn pi_version(&self) -> Pending<String> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Health {
            pi_version: String,
        }
        self.send("GET", "/api/health".into(), None, |response| {
            decode::<Health>(response).map(|health| health.pi_version)
        })
    }

    /// The stream carrying the events of `open`'s agent after its seq, if any.
    pub(crate) fn stream_url(&self, open: Option<(&str, u64)>) -> String {
        let cursor = open.map(|(agent, seq)| format!("{agent}:{seq}")).unwrap_or_default();
        format!("{}/api/stream?open={}", self.base, encode(&cursor))
    }

    /// Makes a request and logs its failure. `known` is the answer it had to the same one. Blocks the
    /// calling thread.
    fn call<T>(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
        known: Option<&Etag>,
        read: impl FnOnce(ureq::Response) -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        let client = ureq::AgentBuilder::new().timeout_connect(CONNECT_TIMEOUT).build();
        let mut request = client.request(method, &format!("{}{path}", self.base));
        if method == "GET" {
            request = request.timeout(GET_TIMEOUT);
        } else {
            // The server refuses other origins and content types, also without a body. No timeout: pi
            // answers a prompt running an extension command only when the command ends, and removing a
            // worktree can take the server ten minutes.
            request = request.set("Origin", &self.base).set("Content-Type", "application/json");
        }
        if let Some(Etag(etag)) = known {
            request = request.set("If-None-Match", etag);
        }
        let response = match body {
            Some(body) => request.send_string(&body.to_string()),
            None => request.call(),
        };
        response.map_err(ApiError::from).and_then(read).inspect_err(|error| {
            // The query can hold what was typed, or a folder.
            let route = path.split('?').next().unwrap_or_default();
            log::error(format_args!("{method} {route}: {}", error.kind()));
        })
    }

    fn send<T: Send + 'static>(
        &self,
        method: &'static str,
        path: String,
        body: Option<Value>,
        read: fn(ureq::Response) -> Result<T, ApiError>,
    ) -> Pending<T> {
        let api = self.clone();
        start(move || api.call(method, &path, body, None, read))
    }

    /// Asks for what may be the same as when it was `known`.
    fn revalidate<T: DeserializeOwned + Send + 'static>(
        &self,
        path: String,
        known: Option<&Etag>,
    ) -> Pending<Revalidated<T>> {
        let (api, known) = (self.clone(), known.cloned());
        start(move || api.call("GET", &path, None, known.as_ref(), revalidated))
    }

    /// Blocks the calling thread.
    pub(crate) fn snapshot(&self, agent: &str) -> Result<Box<Snapshot>, ApiError> {
        self.call("GET", &agent_path(agent, "/snapshot"), None, None, decode)
    }

    // -----------------------------------------------------------------------
    // Agents

    /// Starts a new conversation in the folder `cwd`.
    pub fn open_agent(&self, cwd: &str) -> Pending<AgentInfo> {
        self.send("POST", "/api/agents".into(), Some(json!({ "cwd": cwd })), agent)
    }

    /// Resumes a session file, or returns the agent that has it open.
    pub fn open_session(&self, file: &str) -> Pending<AgentInfo> {
        self.send("POST", "/api/agents".into(), Some(json!({ "sessionFile": file })), agent)
    }

    pub fn close_agent(&self, id: &str) -> Pending<()> {
        self.send("DELETE", agent_path(id, ""), None, ignore_body)
    }

    /// Restarts an agent whose pi exited, under the same id.
    pub fn restart_agent(&self, id: &str) -> Pending<AgentInfo> {
        self.send("POST", agent_path(id, "/restart"), Some(json!({})), agent)
    }

    /// Goes to an entry of the session's tree: to before a user message, whose text pi puts in the composer,
    /// or to right after anything else. `summarize` leaves a summary of the branch that is left, which takes as
    /// long as an answer. `agent_busy` during a run.
    pub fn navigate_tree(&self, agent: &str, entry: &str, summarize: bool) -> Pending<Navigated> {
        let body = json!({ "entryId": entry, "summarize": summarize });
        self.send("POST", agent_path(agent, "/tree/navigate"), Some(body), decode)
    }

    /// Answers the project-trust prompt of an `awaiting_trust` agent.
    pub fn trust_agent(&self, id: &str, trusted: bool) -> Pending<AgentInfo> {
        self.send("POST", agent_path(id, "/trust"), Some(json!({ "trusted": trusted })), agent)
    }

    /// Clears the agent's attention: its conversation has been seen.
    pub fn ack_agent(&self, id: &str) -> Pending<()> {
        self.send("POST", agent_path(id, "/ack"), Some(json!({})), ignore_body)
    }

    /// `dialog` is the `id` of the pending dialog's request.
    pub fn answer_dialog(&self, agent: &str, dialog: &str, answer: DialogAnswer) -> Pending<()> {
        let body = match answer {
            DialogAnswer::Value(value) => json!({ "id": dialog, "value": value }),
            DialogAnswer::Confirmed(confirmed) => json!({ "id": dialog, "confirmed": confirmed }),
            DialogAnswer::Cancelled => json!({ "id": dialog, "cancelled": true }),
        };
        self.send("POST", agent_path(agent, "/ui-responses"), Some(body), ignore_body)
    }

    /// Fuzzy file search in the agent's folder: at most 10 relative paths, best first.
    pub fn search_files(&self, agent: &str, query: &str) -> Pending<Vec<String>> {
        #[derive(Deserialize)]
        struct Body {
            files: Vec<String>,
        }
        let path = agent_path(agent, &format!("/files?q={}", encode(query)));
        self.send("GET", path, None, |response| decode::<Body>(response).map(|body| body.files))
    }

    // -----------------------------------------------------------------------
    // Review

    /// `known` is of the last answer for the same `diff`. `not_a_git_repo` outside a repository,
    /// `invalid_body` for a base that can't be compared with, `pr_not_found` for a pull request that isn't
    /// open in the conversation.
    pub fn git_diff(
        &self,
        agent: &str,
        diff: &DiffOf,
        known: Option<&Etag>,
    ) -> Pending<Revalidated<GitDiff>> {
        let query = match diff {
            DiffOf::Uncommitted => String::new(),
            DiffOf::Branch { base, uncommitted } => {
                format!("?base={}{}", encode(base), if *uncommitted { "&uncommitted=1" } else { "" })
            }
            DiffOf::Pr(number) => format!("?pr={number}"),
        };
        self.revalidate(agent_path(agent, &format!("/git/diff{query}")), known)
    }

    pub fn git_branches(&self, agent: &str) -> Pending<GitBranches> {
        self.send("GET", agent_path(agent, "/git/branches"), None, decode)
    }

    /// Brings the branches of `origin` up to date. `git_failed`, with what git said, when it can't.
    pub fn git_fetch(&self, agent: &str) -> Pending<()> {
        self.send("POST", agent_path(agent, "/git/fetch"), Some(json!({})), ignore_body)
    }

    /// The file at `path`, on disk or as committed in `rev`. `known` is of the last answer for the same
    /// ones. `file_not_found` when it isn't there, `invalid_body` when it is outside the folder.
    pub fn file_content(
        &self,
        agent: &str,
        path: &str,
        rev: Option<&str>,
        known: Option<&Etag>,
    ) -> Pending<Revalidated<FileContent>> {
        let rev = rev.map(|rev| format!("&rev={}", encode(rev))).unwrap_or_default();
        self.revalidate(agent_path(agent, &format!("/files/content?path={}{rev}", encode(path))), known)
    }

    /// Opens the pull request in the conversation, or returns it as it is open there. `pr_not_found`
    /// when the number isn't one's.
    pub fn open_pr(&self, agent: &str, number: u32) -> Pending<PrAttachment> {
        self.send("POST", agent_path(agent, "/prs"), Some(json!({ "number": number })), pr)
    }

    pub fn close_pr(&self, agent: &str, number: u32) -> Pending<()> {
        self.send("DELETE", pr_path(agent, number, ""), None, ignore_body)
    }

    /// Reads the open pull request again and pins it to its latest commits.
    pub fn refresh_pr(&self, agent: &str, number: u32) -> Pending<PrAttachment> {
        self.send("POST", pr_path(agent, number, "/refresh"), Some(json!({})), pr)
    }

    /// Looks for new commits in the conversation's pull requests, which arrive in the stream.
    pub fn poll_prs(&self, agent: &str) -> Pending<()> {
        self.send("POST", agent_path(agent, "/prs/poll"), Some(json!({})), ignore_body)
    }

    // -----------------------------------------------------------------------
    // pi commands

    fn rpc<T: Send + 'static>(
        &self,
        agent: &str,
        command: Value,
        read: fn(ureq::Response) -> Result<T, ApiError>,
    ) -> Pending<T> {
        self.send("POST", agent_path(agent, "/rpc"), Some(command), read)
    }

    /// During a run, `streaming` is required (else `streaming_behavior_required`).
    pub fn prompt(
        &self,
        agent: &str,
        message: &str,
        images: &[Image],
        streaming: Option<StreamingBehavior>,
    ) -> Pending<()> {
        let mut command = message_command("prompt", message, images);
        if let Some(streaming) = streaming {
            command["streamingBehavior"] = json!(streaming);
        }
        self.rpc(agent, command, ignore_body)
    }

    /// Queues a message for the current run's next turn.
    pub fn steer(&self, agent: &str, message: &str, images: &[Image]) -> Pending<()> {
        self.rpc(agent, message_command("steer", message, images), ignore_body)
    }

    /// Queues a message for when the current run ends.
    pub fn follow_up(&self, agent: &str, message: &str, images: &[Image]) -> Pending<()> {
        self.rpc(agent, message_command("follow_up", message, images), ignore_body)
    }

    pub fn abort(&self, agent: &str) -> Pending<()> {
        self.rpc(agent, json!({ "type": "abort" }), ignore_body)
    }

    /// Empties the queue and returns what was in it.
    pub fn clear_queue(&self, agent: &str) -> Pending<Queue> {
        self.rpc(agent, json!({ "type": "clear_queue" }), data)
    }

    pub fn available_models(&self, agent: &str) -> Pending<Vec<Model>> {
        #[derive(Deserialize)]
        struct Models {
            models: Vec<Model>,
        }
        self.rpc(agent, json!({ "type": "get_available_models" }), |response| {
            data::<Models>(response).map(|data| data.models)
        })
    }

    pub fn set_model(&self, agent: &str, provider: &str, model_id: &str) -> Pending<Model> {
        let command = json!({ "type": "set_model", "provider": provider, "modelId": model_id });
        self.rpc(agent, command, data)
    }

    /// The levels the current model supports.
    pub fn available_thinking_levels(&self, agent: &str) -> Pending<Vec<String>> {
        #[derive(Deserialize)]
        struct Levels {
            levels: Vec<String>,
        }
        self.rpc(agent, json!({ "type": "get_available_thinking_levels" }), |response| {
            data::<Levels>(response).map(|data| data.levels)
        })
    }

    pub fn set_thinking_level(&self, agent: &str, level: &str) -> Pending<()> {
        self.rpc(agent, json!({ "type": "set_thinking_level", "level": level }), ignore_body)
    }

    /// Resolves once the compaction is done.
    pub fn compact(&self, agent: &str, instructions: Option<&str>) -> Pending<CompactionResult> {
        let mut command = json!({ "type": "compact" });
        if let Some(instructions) = instructions {
            command["customInstructions"] = json!(instructions);
        }
        self.rpc(agent, command, data)
    }

    pub fn set_session_name(&self, agent: &str, name: &str) -> Pending<()> {
        self.rpc(agent, json!({ "type": "set_session_name", "name": name }), ignore_body)
    }

    pub fn session_stats(&self, agent: &str) -> Pending<SessionStats> {
        self.rpc(agent, json!({ "type": "get_session_stats" }), data)
    }

    /// The user messages `fork` takes, oldest first.
    pub fn fork_messages(&self, agent: &str) -> Pending<Vec<ForkMessage>> {
        #[derive(Deserialize)]
        struct Messages {
            messages: Vec<ForkMessage>,
        }
        self.rpc(agent, json!({ "type": "get_fork_messages" }), |response| {
            data::<Messages>(response).map(|data| data.messages)
        })
    }

    /// Moves the agent to a new session that ends before the user message `entry`.
    pub fn fork(&self, agent: &str, entry: &str) -> Pending<ForkResult> {
        self.rpc(agent, json!({ "type": "fork", "entryId": entry }), data)
    }

    /// Starts a new session in the same agent. Resolves to whether an extension cancelled it.
    pub fn new_session(&self, agent: &str) -> Pending<bool> {
        self.rpc(agent, json!({ "type": "new_session" }), cancelled)
    }

    /// Continues in a copy of the session. Resolves to whether an extension cancelled it.
    pub fn clone_session(&self, agent: &str) -> Pending<bool> {
        self.rpc(agent, json!({ "type": "clone" }), cancelled)
    }

    pub fn last_assistant_text(&self, agent: &str) -> Pending<Option<String>> {
        #[derive(Deserialize)]
        struct Data {
            text: Option<String>,
        }
        self.rpc(agent, json!({ "type": "get_last_assistant_text" }), |response| {
            data::<Data>(response).map(|data| data.text)
        })
    }

    /// The slash commands of extensions, skills and prompt templates.
    pub fn commands(&self, agent: &str) -> Pending<Vec<SlashCommand>> {
        #[derive(Deserialize)]
        struct Commands {
            commands: Vec<SlashCommand>,
        }
        self.rpc(agent, json!({ "type": "get_commands" }), |response| {
            data::<Commands>(response).map(|data| data.commands)
        })
    }

    /// Starts a shell command and returns its id: the key of its output in `LiveState::bash`.
    pub fn bash(&self, agent: &str, command: &str, exclude_from_context: bool) -> Pending<String> {
        #[derive(Deserialize)]
        struct Started {
            id: String,
        }
        let command =
            json!({ "type": "bash", "command": command, "excludeFromContext": exclude_from_context });
        self.rpc(agent, command, |response| data::<Started>(response).map(|data| data.id))
    }

    pub fn abort_bash(&self, agent: &str) -> Pending<()> {
        self.rpc(agent, json!({ "type": "abort_bash" }), ignore_body)
    }

    // -----------------------------------------------------------------------
    // Sidebar, worktrees and sessions

    /// Pins and collapses, for every client. Returns what that led to: a folder that is gone stays as it was.
    pub fn patch_sidebar(&self, patch: &SidebarPatch) -> Pending<SidebarView> {
        #[derive(Deserialize)]
        struct Body {
            sidebar: SidebarView,
        }
        self.send("PATCH", "/api/sidebar".into(), Some(json!(patch)), |response| {
            decode::<Body>(response).map(|body| body.sidebar)
        })
    }

    /// Makes the worktree `name` of the repository `repo` (`RepoLayout::repo`) on a new branch, named as it
    /// unless `branch` is given, from the `main` or `master` of `origin` as that is by then, and starts a
    /// conversation there. It can take minutes.
    ///
    /// `worktree_exists`, `branch_exists`, `invalid_body` for a name or a branch that can't be one,
    /// `git_failed` with what git said. Of a failure to start the conversation the message says that the
    /// worktree was made.
    pub fn create_worktree(&self, repo: &str, name: &str, branch: Option<&str>) -> Pending<AgentInfo> {
        let mut body = json!({ "repo": repo, "name": name });
        if let Some(branch) = branch {
            body["branch"] = json!(branch);
        }
        self.send("POST", "/api/worktrees".into(), Some(body), agent)
    }

    /// Removes the worktree at `path`, stops its agents and deletes its sessions; its branch stays. It can take
    /// ten minutes. `worktree_dirty` when changes would be lost, unless `force` is set: nothing was stopped
    /// or deleted then, unless they were made meanwhile.
    pub fn remove_worktree(&self, path: &str, force: bool) -> Pending<()> {
        let body = if force { json!({ "path": path, "force": true }) } else { json!({ "path": path }) };
        self.send("DELETE", "/api/worktrees".into(), Some(body), ignore_body)
    }

    /// Moves the session's file to the Trash and stops the agents that have it. One that is gone already is
    /// deleted. `session_not_listed` when the file isn't a session of pi's: its agents were stopped.
    pub fn delete_session(&self, file: &str) -> Pending<()> {
        self.send("DELETE", "/api/sessions".into(), Some(json!({ "file": file })), ignore_body)
    }

    // -----------------------------------------------------------------------
    // Catalog

    pub fn list_projects(&self) -> Pending<Vec<ProjectSummary>> {
        #[derive(Deserialize)]
        struct Body {
            projects: Vec<ProjectSummary>,
        }
        self.send("GET", "/api/projects".into(), None, |response| {
            decode::<Body>(response).map(|body| body.projects)
        })
    }

    /// Sessions of the folder `cwd`, or of every folder, most recently prompted first.
    pub fn list_sessions(&self, cwd: Option<&str>) -> Pending<Vec<SessionSummary>> {
        let query = cwd.map(|cwd| format!("?cwd={}", encode(cwd))).unwrap_or_default();
        self.send("GET", format!("/api/sessions{query}"), None, sessions)
    }

    /// Sessions whose folder or name contains `query`, most recently prompted first.
    pub fn search_sessions(&self, query: &str) -> Pending<Vec<SessionSummary>> {
        self.send("GET", format!("/api/sessions?q={}", encode(query)), None, sessions)
    }

    /// Folders under the server's home that start with `prefix`, which may start with `~`.
    pub fn list_dirs(&self, prefix: &str) -> Pending<Vec<DirSuggestion>> {
        #[derive(Deserialize)]
        struct Body {
            dirs: Vec<DirSuggestion>,
        }
        self.send("GET", format!("/api/fs/dirs?prefix={}", encode(prefix)), None, |response| {
            decode::<Body>(response).map(|body| body.dirs)
        })
    }
}
