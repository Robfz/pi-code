//! A conversation, open or left recently: its session, the transcript as list rows, and what the
//! reader expanded.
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

/// Views are released this many rows from the viewport. More than a window shows, whose rows would
/// otherwise be parsed again at every frame.
const FAR: usize = 100;

/// A reader scrolling down follows the end again from this close to it.
const REACH: Pixels = px(80.);

/// The view of a text, held to outlive the frames that draw it.
struct HeldView {
    /// The row it is in.
    ix: usize,
    view: Entity<TextViewState>,
}

pub struct Conversation {
    pub agent_id: String,
    /// None until the first snapshot lands.
    pub session: Option<Session>,
    /// A snapshot is in flight, which supersedes the agent's events.
    pub refetching: bool,
    /// Its events since it was left are still to come, so what it says may be over: it is shown but
    /// takes no message or answer.
    pub behind: bool,
    /// Why the snapshot, which arrived, can't be shown. No other is in flight then.
    pub error: Option<SharedString>,
    pub list: ListState,
    /// The reader's last scroll was down.
    pub scrolled_down: bool,
    /// Something arrived at the end while the reader was away from it.
    pub has_news: bool,
    committed: Vec<Row>,
    /// The branch `committed` was built from.
    branch: Vec<String>,
    live: Vec<Row>,
    results: HashMap<String, ToolOutcome>,
    expanded: HashSet<SharedString>,
    /// Ids of the dialogs answered here, which the server may not have resolved yet.
    answered: HashSet<String>,
    /// The views of streaming texts and of the long ones near the viewport, by the text's key (see
    /// `texts`). A streamed text's outlives its commit.
    views: HashMap<SharedString, HeldView>,
}

impl Conversation {
    pub fn new(agent_id: String) -> Self {
        let list = ListState::new(0, ListAlignment::Bottom, px(400.));
        list.set_follow_mode(FollowMode::Tail);
        Self {
            agent_id,
            session: None,
            refetching: false,
            behind: false,
            error: None,
            list,
            scrolled_down: false,
            has_news: false,
            committed: Vec::new(),
            branch: Vec::new(),
            live: Vec::new(),
            results: HashMap::new(),
            expanded: HashSet::new(),
            answered: HashSet::new(),
            views: HashMap::new(),
        }
    }

    pub fn row(&self, ix: usize) -> Option<&Row> {
        self.committed.get(ix).or_else(|| self.live.get(ix - self.committed.len()))
    }

    /// Whether the reader is at the end, or came back close enough to follow it once it grows.
    pub fn is_at_end(&self) -> bool {
        let list = &self.list;
        let below = list.max_offset_for_scrollbar().y + list.scroll_px_offset_for_scrollbar().y;
        list.is_following_tail()
            || list.logical_scroll_top().item_ix >= list.item_count()
            || self.scrolled_down && below < REACH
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

    /// The Markdown texts that the row at `ix` shows, each with its key.
    pub fn texts(&self, ix: usize) -> Vec<(SharedString, SharedString)> {
        let Some(row) = self.row(ix) else { return Vec::new() };
        let part = |name: &str| SharedString::from(format!("{}:{name}", row.key));
        match &row.kind {
            RowKind::Text { text } => vec![(row.key.clone(), text.clone())],
            RowKind::Bash { output, .. } => vec![(row.key.clone(), fence("", output))],
            RowKind::Tool { args, .. } if self.is_expanded(&row.key) => {
                let outcome = self.outcome(&row.key);
                let patch = outcome.as_ref().and_then(|outcome| outcome.patch.as_ref());
                let input = patch.map_or_else(|| fence("json", args), |patch| fence("diff", patch));
                let output = outcome.map(|outcome| outcome.output).filter(|output| !output.is_empty());
                let output = output.map(|output| (part("out"), fence("", &output)));
                [(part("in"), input)].into_iter().chain(output).collect()
            }
            _ => Vec::new(),
        }
    }

    /// The view held for the text `key`.
    pub fn view(&self, key: &SharedString) -> Option<&Entity<TextViewState>> {
        self.views.get(key).map(|held| &held.view)
    }

    /// Holds the view of the text `key` in the row at `ix`, until that is far from the viewport.
    pub fn hold_view(&mut self, ix: usize, key: SharedString, view: Entity<TextViewState>) {
        self.views.insert(key, HeldView { ix, view });
    }

    /// Whether the row at `ix` has its final height: a long text is parsed in the background, and
    /// empty until then.
    pub fn is_measurable(&self, ix: usize, cx: &App) -> bool {
        !self.views.values().any(|held| held.ix == ix && held.view.read(cx).is_parsing())
    }

    /// Drops the views of the committed rows far from the viewport.
    pub fn release_far_views(&mut self) {
        let (top, committed) = (self.list.logical_scroll_top().item_ix, self.committed.len());
        self.views.retain(|_, held| held.ix >= committed || held.ix.abs_diff(top) <= FAR);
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
        let (at_end, count) = (self.is_at_end(), self.list.item_count());
        if transcript_changed {
            self.sync_committed(cx);
        }
        let grew = self.sync_live(cx);
        if grew || self.list.item_count() > count {
            if at_end {
                self.list.set_follow_mode(FollowMode::Tail);
            } else {
                self.has_news = true;
            }
        }
        // Also here: a window out of sight isn't drawn, however long the run.
        self.release_far_views();
    }

    /// Brings the committed rows up to the active branch: appends when it grew, else rebuilds.
    fn sync_committed(&mut self, cx: &mut App) {
        let Some(session) = &self.session else { return };
        let branch = session.active_branch();
        let grew = branch.len() >= self.branch.len()
            && self.branch.iter().zip(&branch).all(|(id, entry)| *id == entry.id);
        let old_len = self.committed.len();
        if !grew {
            self.branch.clear();
            self.committed.clear();
            self.results.clear();
            self.expanded.clear();
            self.views.clear();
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
        for (row, ix) in added.iter().zip(old_len..) {
            if let (RowKind::Text { text }, Some(held)) = (&row.kind, self.views.get_mut(&row.key)) {
                held.ix = ix;
                held.view.update(cx, |view, cx| view.set_text(text, cx));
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

    /// Rebuilds the live rows and tells the list which of them changed. Returns whether one that
    /// stays did.
    fn sync_live(&mut self, cx: &mut App) -> bool {
        let next = self.session.as_ref().map(|s| rows::live_rows(&s.live)).unwrap_or_default();
        let base = self.committed.len();
        let same = next.iter().zip(&self.live).take_while(|(a, b)| a.key == b.key).count();
        let mut changed = false;
        for (ix, (row, old)) in next.iter().zip(&self.live).take(same).enumerate() {
            if row.version() != old.version() {
                changed = true;
                self.list.remeasure_items(base + ix..base + ix + 1);
            }
        }
        if same < self.live.len() || same < next.len() {
            self.list.splice(base + same..base + self.live.len(), next.len() - same);
        }
        for (row, ix) in next.iter().zip(base..) {
            if let RowKind::Text { text } = &row.kind {
                match self.views.get_mut(&row.key) {
                    Some(held) => {
                        held.ix = ix;
                        held.view.update(cx, |view, cx| view.set_text(text, cx));
                    }
                    None => {
                        let view = cx.new(|cx| TextViewState::markdown(text, cx));
                        self.views.insert(row.key.clone(), HeldView { ix, view });
                    }
                }
            }
        }
        self.live = next;
        // An expanded tool's output grows while it runs.
        let Some(session) = &self.session else { return changed };
        if !session.live.tools.is_empty() {
            for (ix, row) in self.committed.iter().enumerate() {
                if self.expanded.contains(&row.key) && session.live.tools.contains_key(row.key.as_ref()) {
                    self.list.remeasure_items(ix..ix + 1);
                }
            }
        }
        changed
    }
}

/// A fenced code block whose fence is longer than any run of backticks in `text`.
fn fence(language: &str, text: &str) -> SharedString {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let ticks = "`".repeat(longest.max(2) + 1);
    format!("{ticks}{language}\n{text}\n{ticks}").into()
}
