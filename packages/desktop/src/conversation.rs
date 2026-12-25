//! The open conversation: its session, the transcript as list rows, and what the reader expanded.
//!
//! The list is told exactly which rows changed, never reset on an event: a reset loses the scroll
//! position and every measured height.

use std::collections::{HashMap, HashSet};

use gpui_kit::component::text::TextViewState;
use gpui_kit::*;
use pi_code_client::live::PendingDialog;
use pi_code_client::protocol::{EntryBody, Message};
use pi_code_client::session::Session;

use crate::rows::{self, Row, RowKind, ToolOutcome};

pub struct Conversation {
    pub agent_id: String,
    /// None until the first snapshot lands.
    pub session: Option<Session>,
    /// A snapshot is in flight, which supersedes the agent's events.
    pub refetching: bool,
    /// Why the snapshot, which arrived, can't be shown. No other is in flight then.
    pub error: Option<SharedString>,
    pub list: ListState,
    committed: Vec<Row>,
    /// The branch `committed` was built from.
    branch: Vec<String>,
    live: Vec<Row>,
    results: HashMap<String, ToolOutcome>,
    expanded: HashSet<SharedString>,
    /// Ids of the dialogs answered here, which the server may not have resolved yet.
    answered: HashSet<String>,
    /// Views of the blocks that streamed since the conversation was opened, by row key.
    streamed: HashMap<SharedString, Entity<TextViewState>>,
}

impl Conversation {
    pub fn new(agent_id: String) -> Self {
        let list = ListState::new(0, ListAlignment::Bottom, px(400.));
        list.set_follow_mode(FollowMode::Tail);
        Self {
            agent_id,
            session: None,
            refetching: false,
            error: None,
            list,
            committed: Vec::new(),
            branch: Vec::new(),
            live: Vec::new(),
            results: HashMap::new(),
            expanded: HashSet::new(),
            answered: HashSet::new(),
            streamed: HashMap::new(),
        }
    }

    pub fn row(&self, ix: usize) -> Option<&Row> {
        self.committed.get(ix).or_else(|| self.live.get(ix - self.committed.len()))
    }

    /// A tool call's committed result, else its live run.
    pub fn outcome(&self, tool_call_id: &str) -> Option<ToolOutcome> {
        let live = || rows::live_outcome(&self.session.as_ref()?.live, tool_call_id);
        self.results.get(tool_call_id).cloned().or_else(live)
    }

    /// The extension dialogs waiting for an answer, oldest first.
    pub fn waiting_dialogs(&self) -> impl Iterator<Item = &PendingDialog> {
        let dialogs = self.session.iter().flat_map(|session| &session.live.dialogs);
        dialogs.filter(|dialog| !dialog.id().is_some_and(|id| self.answered.contains(id)))
    }

    /// The server has the dialog's answer, or no longer waits for one.
    pub fn dialog_answered(&mut self, id: String) {
        self.answered.insert(id);
    }

    /// Whether a dialog or the trust prompt waits for the user. Nothing else in the conversation
    /// takes input meanwhile.
    pub fn is_asking(&self) -> bool {
        let agent = self.session.as_ref().map(|session| &session.agent);
        agent.is_some_and(|agent| agent.status == "awaiting_trust") || self.waiting_dialogs().next().is_some()
    }

    /// Whether there is nothing to show yet: no row, and no run about to add one.
    pub fn is_empty(&self) -> bool {
        let session = self.session.as_ref();
        self.committed.is_empty()
            && self.live.is_empty()
            && session.is_some_and(|s| s.agent.status != "exited" && !s.live.run.active)
    }

    /// The view of a block that streamed here.
    pub fn streamed_view(&self, key: &SharedString) -> Option<&Entity<TextViewState>> {
        self.streamed.get(key)
    }

    pub fn is_expanded(&self, key: &SharedString) -> bool {
        self.expanded.contains(key)
    }

    /// Expands or collapses the row `key`, at `ix`.
    pub fn toggle(&mut self, ix: usize, key: SharedString) {
        if !self.expanded.remove(&key) {
            self.expanded.insert(key);
        }
        self.list.remeasure_items(ix..ix + 1);
    }

    /// Brings the rows and the list up to the session.
    pub fn sync(&mut self, transcript_changed: bool, cx: &mut App) {
        if transcript_changed {
            self.sync_committed(cx);
        }
        self.sync_live(cx);
    }

    /// Brings the committed rows up to the active branch: appends when it grew, else rebuilds.
    fn sync_committed(&mut self, cx: &mut App) {
        let Some(session) = &self.session else { return };
        let branch = session.active_branch();
        let grew = !self.branch.is_empty()
            && branch.len() >= self.branch.len()
            && self.branch.iter().zip(&branch).all(|(id, entry)| *id == entry.id);
        let old_len = self.committed.len();
        if !grew {
            self.branch.clear();
            self.committed.clear();
            self.results.clear();
        }
        let first = self.branch.len();
        let mut answered = Vec::new();
        for entry in &branch[first..] {
            let known = self.results.len();
            rows::push_entry(entry, &mut self.committed, &mut self.results);
            if self.results.len() != known
                && let EntryBody::Message { message: Message::ToolResult { tool_call_id, .. } } = &entry.body
            {
                answered.push(tool_call_id.as_str());
            }
            self.branch.push(entry.id.clone());
        }
        if !grew {
            self.live.clear();
            self.list.reset(self.committed.len());
            return;
        }
        // Rows that streamed keep their place (and measured height) when they are committed. The last
        // of a text can arrive along with its entry.
        let added = &self.committed[old_len..];
        for row in added {
            if let (RowKind::Text { text }, Some(view)) = (&row.kind, self.streamed.get(&row.key)) {
                view.update(cx, |view, cx| view.set_text(text, cx));
            }
        }
        let kept = added.iter().zip(&self.live).take_while(|(a, b)| a.key == b.key).count();
        self.live.drain(..kept);
        self.list.remeasure_items(old_len..old_len + kept);
        self.list.splice(old_len + kept..old_len + kept, added.len() - kept);
        for (ix, row) in self.committed[..old_len].iter().enumerate() {
            if answered.contains(&row.key.as_ref()) {
                self.list.remeasure_items(ix..ix + 1);
            }
        }
    }

    /// Rebuilds the live rows and tells the list which of them changed.
    fn sync_live(&mut self, cx: &mut App) {
        let next = self.session.as_ref().map(|s| rows::live_rows(&s.live)).unwrap_or_default();
        let base = self.committed.len();
        let same = next.iter().zip(&self.live).take_while(|(a, b)| a.key == b.key).count();
        for (ix, (row, old)) in next.iter().zip(&self.live).take(same).enumerate() {
            if row.version() != old.version() {
                self.list.remeasure_items(base + ix..base + ix + 1);
            }
        }
        if same < self.live.len() || same < next.len() {
            self.list.splice(base + same..base + self.live.len(), next.len() - same);
        }
        for row in &next {
            if let RowKind::Text { text } = &row.kind {
                match self.streamed.get(&row.key) {
                    Some(view) => view.update(cx, |view, cx| view.set_text(text, cx)),
                    None => {
                        let view = cx.new(|cx| TextViewState::markdown(text, cx));
                        self.streamed.insert(row.key.clone(), view);
                    }
                }
            }
        }
        self.live = next;
        // An expanded tool's output grows while it runs.
        let Some(session) = &self.session else { return };
        if !session.live.tools.is_empty() {
            for (ix, row) in self.committed.iter().enumerate() {
                if self.expanded.contains(&row.key) && session.live.tools.contains_key(row.key.as_ref()) {
                    self.list.remeasure_items(ix..ix + 1);
                }
            }
        }
    }
}
