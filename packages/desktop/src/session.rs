//! One conversation: the committed transcript (port of `packages/protocol/src/caches.ts`) next to
//! its live state.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::live::LiveState;
use crate::protocol::{
    AgentInfo, Entry, EntryBody, Git, Message, PiEvent, ServerEvent, SessionState, SessionStats, Snapshot,
    Transcript,
};
use crate::tool_result::{SPAWN_TOOL, subagent_cost};

pub struct Session {
    pub agent: AgentInfo,
    pub state: Option<SessionState>,
    pub transcript: Transcript,
    pub live: LiveState,
    pub stats: Option<SessionStats>,
    pub git_status: Git,
    pub seq: u64,
    /// What the transcript's `spawn` calls cost, on every branch; None without one.
    committed_spend: Option<f64>,
}

impl From<Snapshot> for Session {
    fn from(s: Snapshot) -> Self {
        Self {
            committed_spend: add_spend(None, &s.transcript.entries),
            agent: s.agent,
            state: s.state,
            transcript: s.transcript,
            live: s.live,
            stats: s.stats,
            git_status: s.git_status,
            seq: s.seq,
        }
    }
}

/// `spend` plus the cost of the `spawn` results in `entries`.
fn add_spend(spend: Option<f64>, entries: &[Arc<Entry>]) -> Option<f64> {
    entries.iter().fold(spend, |spend, entry| match &entry.body {
        EntryBody::Message { message: Message::ToolResult(result) } if result.tool_name == SPAWN_TOOL => {
            Some(spend.unwrap_or(0.) + result.payload.details().map_or(0., subagent_cost))
        }
        _ => spend,
    })
}

/// What an applied event asks of the caller.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Applied {
    pub transcript: bool,
    /// git was read again, whether or not that changed the status.
    pub git: bool,
    /// pi just became ready: the snapshot has its state and startup transcript, so refetch it.
    pub became_ready: bool,
}

/// Puts the entries that are held already in the place of the same ones in `entries`: what is made of them
/// (`turns`) holds them too, and an entry never changes.
fn reuse(held: &[Arc<Entry>], entries: &mut [Arc<Entry>]) {
    let held: HashMap<&str, &Arc<Entry>> = held.iter().map(|entry| (entry.id.as_str(), entry)).collect();
    for entry in entries {
        if let Some(held) = held.get(entry.id.as_str()) {
            *entry = (*held).clone();
        }
    }
}

impl Session {
    /// The conversation as the snapshot has it, in the place of `self`.
    pub fn replaced_by(self, mut snapshot: Snapshot) -> Self {
        reuse(&self.transcript.entries, &mut snapshot.transcript.entries);
        snapshot.into()
    }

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
                let fresh: Vec<Arc<Entry>> =
                    entries.into_iter().filter(|e| !known.contains(e.id.as_str())).collect();
                applied.transcript = !fresh.is_empty() || leaf_id != self.transcript.leaf_id;
                self.committed_spend = add_spend(self.committed_spend, &fresh);
                self.transcript.entries.extend(fresh);
                self.transcript.leaf_id = leaf_id;
            }
            ServerEvent::TranscriptReset { mut transcript, state } => {
                reuse(&self.transcript.entries, &mut transcript.entries);
                self.committed_spend = add_spend(None, &transcript.entries);
                self.transcript = transcript;
                self.set_state(state);
                applied.transcript = true;
            }
            ServerEvent::State { state } => self.set_state(state),
            ServerEvent::Stats { stats } => self.stats = Some(stats),
            ServerEvent::GitStatus { status } => {
                self.git_status = status;
                applied.git = true;
            }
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

    /// Whether pi takes commands.
    pub fn is_ready(&self) -> bool {
        self.agent.status == "ready"
    }

    /// What the subagents cost, running ones included; None when the conversation has none.
    pub fn subagent_spend(&self) -> Option<f64> {
        let running = self.live.tools.values().filter(|run| run.tool_name == SPAWN_TOOL);
        running.fold(self.committed_spend, |spend, run| {
            let result = run.result.as_ref().filter(|r| !r.is_null()).or(run.partial_result.as_ref());
            let cost = result.and_then(|r| r.get("details")).map_or(0., subagent_cost);
            Some(spend.unwrap_or(0.) + cost)
        })
    }

    /// Entries from the root to the leaf.
    pub fn active_branch(&self) -> Vec<&Arc<Entry>> {
        let by_id: HashMap<&str, &Arc<Entry>> =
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

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn transcript(ids: &[&str]) -> Value {
        let entry =
            |id: &&str| json!({ "id": id, "type": "message", "message": { "role": "user", "content": id } });
        json!({ "entries": ids.iter().map(entry).collect::<Vec<_>>(), "leafId": ids.last() })
    }

    fn snapshot(ids: &[&str]) -> Snapshot {
        let snapshot = json!({ "agent": {}, "transcript": transcript(ids), "live": {}, "seq": 1 });
        serde_json::from_value(snapshot).unwrap()
    }

    #[test]
    fn entries_that_come_again_are_held_once() {
        let mut session = Session::from(snapshot(&["a", "b"]));
        let held = session.transcript.entries.clone();
        let is_held = |session: &Session| {
            session
                .transcript
                .entries
                .iter()
                .zip(&held)
                .map(|(entry, held)| Arc::ptr_eq(entry, held))
                .collect::<Vec<_>>()
        };
        let reset =
            json!({ "type": "transcript_reset", "transcript": transcript(&["a", "b", "c"]), "state": {} });
        session.apply(2, serde_json::from_value(reset).unwrap());
        assert_eq!((session.transcript.entries.len(), is_held(&session)), (3, vec![true, true]));
        let session = session.replaced_by(snapshot(&["a", "d"]));
        assert_eq!(is_held(&session), [true, false]);
    }
}
