//! One conversation: the committed transcript (port of `packages/protocol/src/caches.ts`) next to
//! its live state.

use std::collections::{HashMap, HashSet};

use crate::live::LiveState;
use crate::protocol::{AgentInfo, Entry, PiEvent, ServerEvent, SessionState, Snapshot, Transcript};

pub struct Session {
    pub agent: AgentInfo,
    pub state: Option<SessionState>,
    pub transcript: Transcript,
    pub live: LiveState,
    pub seq: u64,
}

impl From<Snapshot> for Session {
    fn from(s: Snapshot) -> Self {
        Self { agent: s.agent, state: s.state, transcript: s.transcript, live: s.live, seq: s.seq }
    }
}

/// What an applied event asks of the caller.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Applied {
    pub transcript: bool,
    /// pi just became ready: the snapshot has its state and startup transcript, so refetch it.
    pub became_ready: bool,
}

impl Session {
    /// Applies an event once; one at or before `seq` is already included.
    pub fn apply(&mut self, seq: u64, event: ServerEvent) -> Applied {
        if seq <= self.seq {
            return Applied::default();
        }
        self.seq = seq;
        self.live.reduce(&event);
        let mut applied = Applied::default();
        match event {
            ServerEvent::EntriesAppended { entries, leaf_id } => {
                let known: HashSet<&str> = self.transcript.entries.iter().map(|e| e.id.as_str()).collect();
                let fresh: Vec<Entry> =
                    entries.into_iter().filter(|e| !known.contains(e.id.as_str())).collect();
                applied.transcript = !fresh.is_empty() || leaf_id != self.transcript.leaf_id;
                self.transcript.entries.extend(fresh);
                self.transcript.leaf_id = leaf_id;
            }
            ServerEvent::TranscriptReset { transcript, state } => {
                self.transcript = transcript;
                self.set_state(state);
                applied.transcript = true;
            }
            ServerEvent::State { state } => self.set_state(state),
            ServerEvent::AgentStatus { agent } => {
                applied.became_ready = self.agent.status != "ready" && agent.status == "ready";
                self.agent = agent;
            }
            ServerEvent::Pi { event, .. } => match event {
                PiEvent::ThinkingLevelChanged { level } => {
                    if let Some(state) = &mut self.state {
                        state.thinking_level = Some(level);
                    }
                }
                PiEvent::SessionInfoChanged { name } => {
                    if let Some(state) = &mut self.state {
                        state.session_name.clone_from(&name);
                    }
                    self.agent.session_name = name;
                }
                PiEvent::AgentStart => self.agent.is_streaming = true,
                PiEvent::AgentSettled => self.agent.is_streaming = false,
                _ => {}
            },
            _ => {}
        }
        applied
    }

    fn set_state(&mut self, state: SessionState) {
        self.agent.session_file.clone_from(&state.session_file);
        self.agent.session_id.clone_from(&state.session_id);
        self.agent.session_name.clone_from(&state.session_name);
        self.state = Some(state);
    }

    /// Entries from the root to the leaf.
    pub fn active_branch(&self) -> Vec<&Entry> {
        let by_id: HashMap<&str, &Entry> =
            self.transcript.entries.iter().map(|e| (e.id.as_str(), e)).collect();
        let mut seen = HashSet::new();
        let mut branch = Vec::new();
        let mut id = self.transcript.leaf_id.as_deref();
        while let Some(entry) = id.filter(|id| seen.insert(*id)).and_then(|id| by_id.get(id)) {
            branch.push(*entry);
            id = entry.parent_id.as_deref();
        }
        branch.reverse();
        branch
    }
}
