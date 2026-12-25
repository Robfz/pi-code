//! What the server says: agents, sessions, branches, the connection and the open conversation.
//! Views hold the store, observe it, and send requests through `api` from their own tasks; the
//! results come back as stream events.

use std::collections::HashMap;
use std::time::Duration;

use gpui_kit::*;
use pi_code_client::api::Api;
use pi_code_client::client::{Client, Update};
use pi_code_client::protocol::{AgentInfo, PiEvent, ServerEvent, SessionSummary, StreamFrame};
use pi_code_client::session::Session;

use crate::conversation::Conversation;
use crate::drafts::Drafts;

/// Updates are applied at most this often: each draws the window, and text that streams at 30 frames
/// a second reads no worse than at 60.
const UPDATE_INTERVAL: Duration = Duration::from_millis(33);

/// How many conversations are kept as they were left, next to the open one.
pub const RECENT: usize = 7;

/// The state of the event stream.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Connection {
    /// Nothing arrived yet.
    Connecting,
    Live,
    Reconnecting,
}

/// The agents, sessions, branches or connection changed: what the list of conversations shows. The
/// open conversation has the store's notifications to itself, as they come with every streamed word.
pub struct OverviewChanged;

impl EventEmitter<OverviewChanged> for Store {}

pub struct Store {
    pub api: Api,
    pub agents: HashMap<String, AgentInfo>,
    /// By session file.
    pub sessions: HashMap<String, SessionSummary>,
    /// By folder.
    pub branches: HashMap<String, String>,
    pub connection: Connection,
    /// The conversation on screen.
    pub conversation: Option<Conversation>,
    /// Those left last, the latest at the end. Their events aren't followed: the server replays them
    /// from the session's `seq` when one is opened again.
    recent: Vec<Conversation>,
    /// The conversation to open if its agent is among those the server lists first.
    restoring: Option<String>,
    /// What is typed in the composer. An entity of its own: typing changes nothing else.
    pub drafts: Entity<Drafts>,
    client: Client,
    window_active: bool,
}

/// Whether the update ends a message whose entry comes with the next one: the server sends both at once.
/// Between them the message is neither live nor committed, and what shows it would go and come back.
fn awaits_entry(update: &Update) -> bool {
    let Update::Frame { frame, .. } = update else { return false };
    let StreamFrame::Event { event: ServerEvent::Pi { event, .. }, .. } = &**frame else { return false };
    matches!(event, PiEvent::MessageEnd { .. })
}

/// The first line of the conversation's name, else of its session's name or first message.
pub fn conversation_title(name: Option<&str>, session: Option<&SessionSummary>) -> SharedString {
    let title = name.or_else(|| session.and_then(|s| s.name.as_deref().or(s.first_message.as_deref())));
    let line = title.and_then(|title| title.lines().next()).filter(|line| !line.is_empty());
    line.unwrap_or("New conversation").to_owned().into()
}

impl Store {
    pub fn new(api: Api, cx: &mut Context<Self>) -> Self {
        let (sender, updates) = async_channel::unbounded();
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            while let Ok(first) = updates.recv().await {
                let mut batch = vec![first];
                batch.extend(std::iter::from_fn(|| updates.try_recv().ok()));
                while batch.last().is_some_and(awaits_entry)
                    && let Ok(next) = updates.recv().await
                {
                    batch.push(next);
                    batch.extend(std::iter::from_fn(|| updates.try_recv().ok()));
                }
                if this.update(cx, |this, cx| this.update_from(batch, cx)).is_err() {
                    return;
                }
                cx.background_executor().timer(UPDATE_INTERVAL).await;
            }
        })
        .detach();

        let client = Client::new(api.clone(), sender);
        client.connect(None);
        let drafts = cx.new(|cx| Drafts::new(api.base(), cx));
        Self {
            api,
            agents: HashMap::new(),
            sessions: HashMap::new(),
            branches: HashMap::new(),
            connection: Connection::Connecting,
            conversation: None,
            recent: Vec::new(),
            restoring: None,
            drafts,
            client,
            window_active: false,
        }
    }

    /// The open conversation's session, once its snapshot landed.
    pub fn session(&self) -> Option<&Session> {
        self.conversation.as_ref()?.session.as_ref()
    }

    /// The agent of the open conversation, also before its snapshot landed.
    pub fn open_agent(&self) -> Option<&AgentInfo> {
        let conversation = self.conversation.as_ref()?;
        match &conversation.session {
            Some(session) => Some(&session.agent),
            None => self.agents.get(&conversation.agent_id),
        }
    }

    pub fn is_open(&self, agent_id: &str) -> bool {
        self.conversation.as_ref().is_some_and(|c| c.agent_id == agent_id)
    }

    /// Whether the open conversation waits for an answer before anything else.
    pub fn is_asking(&self) -> bool {
        self.conversation.as_ref().is_some_and(Conversation::is_asking)
    }

    /// Whether the open conversation still catches up with what happened since it was left.
    pub fn is_behind(&self) -> bool {
        self.conversation.as_ref().is_some_and(|conversation| conversation.behind)
    }

    /// Hides the open conversation's dialog, whose answer the server has.
    pub fn dialog_answered(&mut self, id: String, cx: &mut Context<Self>) {
        if let Some(conversation) = &mut self.conversation {
            conversation.dialog_answered(id);
            cx.notify();
        }
    }

    /// The conversation the user is looking at: the open one, while the window is active.
    pub fn seen(&self) -> Option<&str> {
        self.conversation.as_ref().filter(|_| self.window_active).map(|c| c.agent_id.as_str())
    }

    /// Opens the agent's conversation, as it was left if that wasn't long ago, and marks it seen.
    pub fn select(&mut self, agent_id: String, cx: &mut Context<Self>) {
        self.restoring = None;
        if !self.is_open(&agent_id) {
            self.show(agent_id, cx);
            self.ack();
        }
    }

    /// Opens the agent's conversation once the server lists it, unless another is opened first.
    pub fn restore(&mut self, agent_id: Option<String>) {
        self.restoring = agent_id;
    }

    /// Whether the conversation to restore, if any, is still to be opened or given up.
    pub fn is_restoring(&self) -> bool {
        self.restoring.is_some()
    }

    fn show(&mut self, agent_id: String, cx: &mut Context<Self>) {
        self.leave();
        if let Some(ix) = self.recent.iter().position(|c| c.agent_id == agent_id) {
            self.reopen(ix);
        } else {
            self.open(agent_id, cx);
        }
        let excess = self.recent.len().saturating_sub(RECENT);
        self.recent.drain(..excess);
        cx.notify();
    }

    /// Keeps the open conversation for later, if there is anything to keep.
    fn leave(&mut self) {
        // The snapshot on its way is of the conversation being left.
        self.client.cancel_snapshot();
        if let Some(mut conversation) = self.conversation.take().filter(|c| c.session.is_some()) {
            conversation.release_kept();
            self.recent.push(conversation);
        }
    }

    fn reopen(&mut self, ix: usize) {
        let mut conversation = self.recent.remove(ix);
        conversation.behind = true;
        let superseded = conversation.refetching;
        if let Some(session) = &conversation.session {
            self.client.connect(Some((&conversation.agent_id, session.seq)));
        }
        self.conversation = Some(conversation);
        if superseded {
            self.refetch();
        }
    }

    fn open(&mut self, agent_id: String, cx: &mut Context<Self>) {
        let conversation = Conversation::new(agent_id);
        let store = cx.weak_entity();
        conversation.list.set_item_measurement_readiness(move |ix, cx| {
            let store = store.upgrade();
            let conversation = store.as_ref().and_then(|store| store.read(cx).conversation.as_ref());
            conversation.is_none_or(|conversation| conversation.is_measurable(ix, cx))
        });
        self.conversation = Some(conversation);
        self.refetch();
    }

    /// Opens or closes what is under `key` in the row `row` of the open conversation.
    pub fn set_open(&mut self, row: &SharedString, key: SharedString, open: bool, cx: &mut Context<Self>) {
        if let Some(conversation) = &mut self.conversation {
            conversation.set_open(row, key, open, cx);
            cx.notify();
        }
    }

    /// The conversation on screen is seen again when the user comes back to the window.
    pub fn set_window_active(&mut self, active: bool, cx: &mut Context<Self>) {
        self.window_active = active;
        cx.notify();
        if active {
            self.ack();
        }
    }

    pub fn title(&self, agent: &AgentInfo) -> SharedString {
        let session = agent.session_file.as_ref().and_then(|file| self.sessions.get(file));
        conversation_title(agent.session_name.as_deref(), session)
    }

    /// Clears the attention of the conversation on screen. A failure is ignored: the next occasion
    /// acks again.
    fn ack(&self) {
        if let Some(conversation) = &self.conversation {
            drop(self.api.ack_agent(&conversation.agent_id));
        }
    }

    /// Asks again for the snapshot that couldn't be read.
    pub fn retry(&mut self, cx: &mut Context<Self>) {
        self.refetch();
        cx.notify();
    }

    fn refetch(&mut self) {
        if let Some(conversation) = &mut self.conversation {
            conversation.refetching = true;
            conversation.error = None;
            self.client.fetch_snapshot(&conversation.agent_id);
        }
    }

    fn set_sessions(&mut self, sessions: Vec<SessionSummary>) {
        self.sessions = sessions.into_iter().map(|s| (s.file.clone(), s)).collect();
    }

    fn update_from(&mut self, updates: Vec<Update>, cx: &mut Context<Self>) {
        let connection = self.connection;
        let mut conversation_changed = false;
        let mut transcript_changed = false;
        let mut overview_changed = false;
        for update in updates {
            match update {
                Update::Frame { generation, frame } if self.client.is_current_stream(generation) => {
                    self.connection = Connection::Live;
                    conversation_changed |= self.concerns_open(&frame);
                    overview_changed |= !matches!(
                        *frame,
                        StreamFrame::Event { .. } | StreamFrame::Resync { .. } | StreamFrame::Unknown
                    );
                    let is_baseline = matches!(*frame, StreamFrame::Baseline { .. });
                    transcript_changed |= self.apply_frame(*frame);
                    if is_baseline {
                        self.prune_drafts(cx);
                        self.finish_restoring(cx);
                    }
                }
                Update::Lost { generation } if self.client.is_current_stream(generation) => {
                    if self.connection == Connection::Live {
                        self.connection = Connection::Reconnecting;
                    }
                }
                Update::Snapshot { request, snapshot } if self.client.is_current_request(request) => {
                    let Some(conversation) =
                        self.conversation.as_mut().filter(|c| c.agent_id == snapshot.agent.id)
                    else {
                        continue;
                    };
                    self.client.connect(Some((&snapshot.agent.id, snapshot.seq)));
                    conversation.refetching = false;
                    conversation.session = Some(match conversation.session.take() {
                        Some(session) => session.replaced_by(*snapshot),
                        None => Session::from(*snapshot),
                    });
                    conversation_changed = true;
                    transcript_changed = true;
                }
                Update::Gone { request } if self.client.is_current_request(request) => {
                    self.conversation = None;
                    conversation_changed = true;
                }
                Update::Unreadable { request, error } if self.client.is_current_request(request) => {
                    if let Some(conversation) = &mut self.conversation {
                        // What it had is out of date from here on.
                        conversation.session = None;
                        conversation.error = Some(error.to_string().into());
                        conversation_changed = true;
                    }
                }
                _ => {}
            }
        }
        if conversation_changed {
            if let Some(conversation) = &mut self.conversation {
                conversation.sync(transcript_changed, cx);
            }
            cx.notify();
        }
        if overview_changed || self.connection != connection {
            cx.emit(OverviewChanged);
        }
    }

    /// Whether the frame can change the open conversation.
    fn concerns_open(&self, frame: &StreamFrame) -> bool {
        match frame {
            StreamFrame::Event { agent_id, .. }
            | StreamFrame::Resync { agent_id }
            | StreamFrame::AgentClosed { agent_id } => self.is_open(agent_id),
            StreamFrame::Agent { agent } => self.is_open(&agent.id),
            StreamFrame::Baseline { .. } => true,
            StreamFrame::Catalog { .. } | StreamFrame::Branch { .. } | StreamFrame::Unknown => false,
        }
    }

    /// Drops the drafts of closed conversations. The open one may be newer than the agents listed.
    fn prune_drafts(&self, cx: &mut Context<Self>) {
        self.drafts.update(cx, |drafts, _| {
            drafts.prune(|agent| self.agents.contains_key(agent) || self.is_open(agent));
        });
    }

    /// Opens the conversation to restore if its agent is listed. The user hasn't seen it while the
    /// window is inactive: it is acked once that is active.
    fn finish_restoring(&mut self, cx: &mut Context<Self>) {
        if let Some(agent_id) = self.restoring.take().filter(|id| self.agents.contains_key(id)) {
            self.show(agent_id, cx);
            if self.window_active {
                self.ack();
            }
        }
    }

    /// Returns whether the open conversation's transcript changed.
    fn apply_frame(&mut self, frame: StreamFrame) -> bool {
        match frame {
            StreamFrame::Baseline { agents, sessions, branches } => {
                self.agents = agents.into_iter().map(|a| (a.id.clone(), a)).collect();
                self.set_sessions(sessions);
                self.branches = branches;
                self.recent.retain(|c| self.agents.contains_key(&c.agent_id));
                // Another `startedAt` means the agent was restarted, with a new event log.
                let hydrated = self.conversation.as_ref().filter(|c| !c.refetching);
                if let Some(session) = hydrated.and_then(|c| c.session.as_ref()) {
                    match self.agents.get(&session.agent.id) {
                        None => self.conversation = None,
                        Some(agent) if agent.started_at != session.agent.started_at => self.refetch(),
                        Some(_) => {}
                    }
                }
                // The events it missed come right after this frame, unless a snapshot replaces them.
                if let Some(conversation) = self.conversation.as_mut().filter(|c| !c.refetching) {
                    conversation.behind = false;
                }
            }
            StreamFrame::Event { agent_id, seq, event } => {
                let hydrated = self.conversation.as_mut().filter(|c| c.agent_id == agent_id && !c.refetching);
                let Some(session) = hydrated.and_then(|c| c.session.as_mut()) else { return false };
                let applied = session.apply(seq, event);
                if applied.became_ready {
                    self.refetch();
                }
                return applied.transcript;
            }
            StreamFrame::Resync { agent_id } => {
                let hydrated = self.conversation.as_mut().filter(|c| c.agent_id == agent_id && !c.refetching);
                if let Some(conversation) = hydrated {
                    conversation.behind = true;
                    self.refetch();
                }
            }
            StreamFrame::Agent { agent } => {
                let previous = self.agents.get(&agent.id).map_or("none", |a| a.attention.as_str());
                let raised = agent.attention != "none" && agent.attention != previous;
                if raised && self.window_active && self.is_open(&agent.id) {
                    self.ack();
                }
                self.agents.insert(agent.id.clone(), agent);
            }
            StreamFrame::AgentClosed { agent_id } => {
                self.agents.remove(&agent_id);
                self.recent.retain(|c| c.agent_id != agent_id);
                if self.is_open(&agent_id) {
                    self.conversation = None;
                }
            }
            StreamFrame::Catalog { sessions } => self.set_sessions(sessions),
            StreamFrame::Branch { cwd, branch: Some(branch) } => {
                self.branches.insert(cwd, branch);
            }
            StreamFrame::Branch { cwd, branch: None } => {
                self.branches.remove(&cwd);
            }
            StreamFrame::Unknown => {}
        }
        false
    }
}
