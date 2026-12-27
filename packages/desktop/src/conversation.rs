//! A conversation, open or left recently: its session, the transcript as list rows, and what the
//! reader opened.
//!
//! The list is told exactly which rows changed, never reset on an event: a reset loses the scroll
//! position and every measured height.

use std::any::Any;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::*;
use pi_code_client::live::{LiveState, PendingDialog};
use pi_code_client::session::Session;
use pi_code_client::tool_result::ToolPayload;
use pi_code_client::turns::{Step, StepKind, Turns};
use serde_json::Value;

use crate::rows::{KeptParts, Projection, Row, RowKind};
use crate::tools::ToolCall;
use crate::views::markdown::MarkdownView;

/// Views are released this many rows from the viewport. More than a window shows, whose rows would
/// otherwise be parsed again at every frame.
const FAR: usize = 100;

/// A reader scrolling down follows the end again from this close to it.
const REACH: Pixels = px(80.);

/// The view of a text, held to outlive the frames that draw it.
struct HeldView {
    /// The row it is in.
    ix: usize,
    view: MarkdownView,
}

/// What a row made to draw itself, held while it is drawn.
struct Kept {
    /// The version the row had.
    version: u64,
    value: Rc<dyn Any>,
    /// Whether the last frame used it.
    used: bool,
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
    /// The conversation's folder.
    cwd: SharedString,
    turns: Turns,
    rows: Vec<Rc<Row>>,
    /// The first row of each turn shown.
    starts: Vec<usize>,
    /// What the running calls returned so far.
    payloads: HashMap<String, LivePayload>,
    /// What the reader opened or closed, by the key of a row or of a section in its body.
    opened: HashMap<SharedString, bool>,
    /// Ids of the dialogs answered here, which the server may not have resolved yet.
    answered: HashSet<String>,
    /// The views of streaming texts and of the long ones near the viewport, by the text's key. A
    /// streamed text's outlives its commit.
    views: HashMap<SharedString, HeldView>,
    /// What the rows in sight made to draw themselves, by the key of a part of a row.
    kept: RefCell<HashMap<SharedString, Kept>>,
    parts: KeptParts,
    /// Where to keep a row, when the one at the top of the viewport went.
    pin: Option<Pin>,
}

/// The row `row` is to be `y` below the top of the viewport.
struct Pin {
    row: SharedString,
    y: Pixels,
}

/// The latest result of a running call, final or partial, read once each time it is replaced.
struct LivePayload {
    source: Arc<Value>,
    is_final: bool,
    payload: Arc<ToolPayload>,
}

/// What a conversation asks the user.
#[derive(Clone, Debug, PartialEq)]
pub enum Question {
    /// Whether to trust the project.
    Trust,
    /// What an extension's dialog with this id says.
    Dialog(Option<String>),
}

impl Conversation {
    pub fn new(agent_id: String) -> Self {
        let list = ListState::new(0, ListAlignment::Top, px(400.));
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
            cwd: SharedString::default(),
            turns: Turns::default(),
            rows: Vec::new(),
            starts: Vec::new(),
            payloads: HashMap::new(),
            opened: HashMap::new(),
            answered: HashSet::new(),
            views: HashMap::new(),
            kept: RefCell::default(),
            parts: KeptParts::default(),
            pin: None,
        }
    }

    pub fn row(&self, ix: usize) -> Option<&Rc<Row>> {
        self.rows.get(ix)
    }

    /// Whether the reader is at the end, or came back close enough to follow it once it grows.
    pub fn is_at_end(&self) -> bool {
        let list = &self.list;
        let below = list.max_offset_for_scrollbar().y + list.scroll_px_offset_for_scrollbar().y;
        list.is_following_tail()
            || list.logical_scroll_top().item_ix >= list.item_count()
            || self.scrolled_down && below < REACH
    }

    /// Takes note that the reader scrolls by `delta`, up when it is positive.
    pub fn scrolled(&mut self, delta: Pixels) {
        if delta != px(0.) {
            self.scrolled_down = delta < px(0.);
        }
    }

    /// Scrolls as the list does for a turn of the wheel.
    pub fn scroll_by(&mut self, delta: Pixels) {
        self.scrolled(delta);
        self.list.scroll_by(-delta);
    }

    /// The call of a tool step, with its result or what its run has so far.
    pub fn call(&self, step: &Step) -> Option<ToolCall> {
        Some(self.call_in(self.session.as_ref()?, step))
    }

    fn call_in(&self, session: &Session, step: &Step) -> ToolCall {
        let live = &session.live;
        let asked = match &step.kind {
            StepKind::Tool(call) => call.clone(),
            _ => Default::default(),
        };
        let committed = self.turns.result(&step.key);
        let run = live.tools.get(&*step.key);
        let payload = self.payloads.get(&*step.key).filter(|_| committed.is_none());
        let payload =
            |is_final| payload.filter(|live| live.is_final == is_final).map(|live| live.payload.clone());
        ToolCall {
            name: run.map_or(asked.name, |run| run.tool_name.as_str().into()),
            args: run.and_then(|run| run.args.clone()).unwrap_or(asked.args),
            args_text: asked.args_text,
            status: self.turns.step_status(live, step),
            result: committed.map(|result| result.payload.clone()).or_else(|| payload(true)),
            partial: payload(false),
            duration_ms: match committed {
                Some(result) => result.duration_ms,
                None => run.and_then(|run| run.duration_ms),
            },
            started_at: run.filter(|_| committed.is_none()).and_then(|run| run.started_at),
            curator_url: live.curator.get(&*step.key).map(|url| url.clone().into()),
            cwd: self.cwd.clone(),
        }
    }

    pub fn turns(&self) -> &Turns {
        &self.turns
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

    /// What waits for the user, if anything does. Nothing else in the conversation takes input meanwhile.
    pub fn question(&self) -> Option<Question> {
        let agent = &self.session.as_ref()?.agent;
        if agent.status == "awaiting_trust" {
            return Some(Question::Trust);
        }
        self.waiting_dialogs().next().map(|dialog| Question::Dialog(dialog.id().map(str::to_owned)))
    }

    pub fn is_asking(&self) -> bool {
        self.question().is_some()
    }

    /// Whether there is nothing to show yet: no row, and no run about to add one.
    pub fn is_empty(&self) -> bool {
        let session = self.session.as_ref();
        self.rows.is_empty() && session.is_some_and(|s| s.agent.status != "exited" && !s.live.run.active)
    }

    /// The view held for the text `key`.
    pub fn view(&self, key: &SharedString) -> Option<&MarkdownView> {
        self.views.get(key).map(|held| &held.view)
    }

    pub fn view_mut(&mut self, key: &SharedString) -> Option<&mut MarkdownView> {
        self.views.get_mut(key).map(|held| &mut held.view)
    }

    /// Holds the view of the text `key` in the row at `ix`, until that is far from the viewport.
    pub fn hold_view(&mut self, ix: usize, key: SharedString, view: MarkdownView) {
        self.views.insert(key, HeldView { ix, view });
    }

    /// Whether the row at `ix` has its final height: a long text is parsed in the background, and
    /// empty until then.
    pub fn is_measurable(&self, ix: usize, cx: &App) -> bool {
        !self.views.values().any(|held| held.ix == ix && held.view.state().read(cx).is_parsing())
    }

    /// Drops the views of the rows far from the viewport, but for those that stream: they would be
    /// parsed from the start at the next word.
    pub fn release_far_views(&mut self) {
        let top = self.list.logical_scroll_top().item_ix;
        let rows = &self.rows;
        self.views.retain(|_, held| {
            let streams =
                rows.get(held.ix).and_then(|row| answer_text(row)).is_some_and(|(_, streams)| streams);
            streams || held.ix.abs_diff(top) <= FAR
        });
    }

    /// What is kept under `key`, with the version that its row had.
    pub fn kept(&self, key: &str) -> Option<(u64, Rc<dyn Any>)> {
        let mut kept = self.kept.borrow_mut();
        let kept = kept.get_mut(key)?;
        kept.used = true;
        Some((kept.version, kept.value.clone()))
    }

    /// Keeps `value` under `key`, for as long as every frame uses it.
    pub fn keep(&self, key: SharedString, version: u64, value: Rc<dyn Any>) {
        self.kept.borrow_mut().insert(key, Kept { version, value, used: true });
    }

    /// Drops what the rows drawn in the last frame no longer used. Called as another begins.
    pub fn release_unused(&mut self) {
        self.kept.get_mut().retain(|_, kept| std::mem::take(&mut kept.used));
    }

    /// Drops all that is kept for drawing: nothing of the conversation is in sight.
    pub fn release_kept(&mut self) {
        self.kept.get_mut().clear();
    }

    /// Whether what is under `key` is open: as the reader left it, else as `default` says.
    pub fn is_open(&self, key: &str, default: bool) -> bool {
        self.opened.get(key).copied().unwrap_or(default)
    }

    /// Opens or closes what is under `key` in the row `row`: often the row's own key.
    pub fn set_open(&mut self, row: &SharedString, key: SharedString, open: bool, cx: &mut App) {
        let place = |rows: &[Rc<Row>]| rows.iter().position(|other| other.key == *row);
        let Some(ix) = place(&self.rows) else { return };
        self.opened.insert(key, open);
        self.parts.clear();
        // The line stays under the pointer: following the end would move it away from what it opens.
        self.list.pause_following_tail();
        self.scrolled_down = false;
        self.project(self.starts.partition_point(|start| *start <= ix) - 1, cx);
        // A section of its body leaves the row as it was, but for its height.
        if let Some(ix) = place(&self.rows) {
            self.list.remeasure_items(ix..ix + 1);
        }
    }

    /// Brings the rows and the list up to the session.
    pub fn sync(&mut self, transcript_changed: bool, cx: &mut App) {
        let at_end = self.is_at_end();
        let Some(session) = &self.session else { return };
        // The last turn has what is in flight, or did until now.
        let mut from = self.starts.len().saturating_sub(1);
        if transcript_changed {
            let changed = self.turns.sync(session);
            from = from.min(changed.from);
            if changed.rebuilt {
                self.rows.clear();
                self.starts.clear();
                self.opened.clear();
                self.views.clear();
                self.pin = None;
                self.list.reset(0);
                self.list.set_follow_mode(FollowMode::Tail);
                from = 0;
            }
        }
        sync_payloads(&mut self.payloads, &session.live);
        if self.cwd != session.agent.cwd {
            self.cwd = session.agent.cwd.clone().into();
            self.parts.clear();
        }
        // A call can run in an earlier turn.
        let running = session.live.tools.keys().filter_map(|id| self.turns.turn_of(id));
        let change = self.project(running.fold(from, usize::min), cx);
        if at_end && change.any {
            self.list.set_follow_mode(FollowMode::Tail);
        }
        self.has_news |= !at_end && change.content;
        // Also here: a window out of sight isn't drawn, however long the run.
        self.release_far_views();
    }

    /// Makes the rows anew from those of the turn `from` on, and tells the list which changed.
    fn project(&mut self, from: usize, cx: &mut App) -> Change {
        self.parts.begin();
        let Some(session) = &self.session else { return Change::default() };
        let projection = Projection {
            turns: &self.turns,
            live: &session.live,
            cwd: &self.cwd,
            is_open: &|key, default| self.is_open(key, default),
            call: &|step| self.call_in(session, step),
            parts: &self.parts,
        };
        let first = self.starts.get(from).copied().unwrap_or(self.rows.len());
        let (mut rows, mut starts) = (Vec::new(), Vec::new());
        for ix in from..projection.turn_count() {
            starts.push(first + rows.len());
            rows.extend(projection.turn(ix).into_iter().map(Rc::new));
        }
        let end = projection.end(rows.last().or(self.rows[..first].last()).map(|row| &**row));
        rows.extend(end.into_iter().map(Rc::new));
        self.starts.truncate(from);
        self.starts.append(&mut starts);
        let change = self.replace(first, rows);
        self.update_views(first, cx);
        change
    }

    /// Replaces the rows from `first` on. Those with the same key stay: the list keeps their height,
    /// and the row at the top of the viewport its place. When that one goes, the first in sight that
    /// stays is pinned instead.
    fn replace(&mut self, first: usize, rows: Vec<Rc<Row>>) -> Change {
        let old_rows = &self.rows[first..];
        let kept = kept_rows(old_rows, &rows);
        let new_place = |ix: usize| {
            let at = kept.binary_search_by_key(&ix.checked_sub(first)?, |(old, _)| *old).ok()?;
            Some(first + kept[at].1)
        };
        let viewport = self.list.viewport_bounds();
        let top = self.list.logical_scroll_top().item_ix;
        let is_top_gone = top >= first && top < self.rows.len() && new_place(top).is_none();
        if is_top_gone && self.pin.is_none() && !self.list.is_following_tail() {
            let mut in_sight = (top + 1..self.rows.len())
                .map_while(|ix| Some((ix, self.list.bounds_for_item(ix)?.top())))
                .take_while(|(_, y)| *y < viewport.bottom());
            let staying = in_sight.find(|(ix, _)| new_place(*ix).is_some());
            self.pin = staying.map(|(ix, y)| Pin { row: self.rows[ix].key.clone(), y: y - viewport.top() });
        }

        let mut change = Change::default();
        let (mut old, mut new) = (0, 0);
        for (next_old, next_new) in kept.iter().copied().chain([(old_rows.len(), rows.len())]) {
            if next_old > old || next_new > new {
                let at = first + new;
                self.list.splice(at..at + next_old - old, next_new - new);
                change.any = true;
                change.content |= rows[new..next_new].iter().any(|row| row.is_content());
            }
            if let (Some(before), Some(row)) = (old_rows.get(next_old), rows.get(next_new))
                && row.version != before.version
            {
                self.list.remeasure_items(first + next_new..first + next_new + 1);
                change.any = true;
                change.content |= row.is_content();
            }
            (old, new) = (next_old + 1, next_new + 1);
        }
        self.views.retain(|_, held| {
            let place = if held.ix < first { Some(held.ix) } else { new_place(held.ix) };
            held.ix = place.unwrap_or(held.ix);
            place.is_some()
        });
        self.rows.truncate(first);
        self.rows.extend(rows);
        change
    }

    /// The row to put in its place before the next frame, with its index.
    pub fn take_pin(&mut self) -> Option<(usize, Pixels)> {
        let pin = self.pin.take().filter(|_| !self.list.is_following_tail())?;
        Some((self.rows.iter().position(|row| row.key == pin.row)?, pin.y))
    }

    /// Brings the held views of the answers from the row `first` on up to their texts.
    fn update_views(&mut self, first: usize, cx: &mut App) {
        for row in self.rows.iter().skip(first) {
            let Some((text, streams)) = answer_text(row) else { continue };
            if let Some(held) = self.views.get_mut(&row.key) {
                held.view.update(&text.clone().into(), streams, cx);
            }
        }
    }
}

/// What replacing rows did.
#[derive(Clone, Copy, Default)]
struct Change {
    any: bool,
    /// Something was said or done, rather than folded or summed up.
    content: bool,
}

/// The most rows of `old` that are in `new` in the same order, as their places in both: of rows that
/// moved, those that didn't move past each other.
fn kept_rows(old: &[Rc<Row>], new: &[Rc<Row>]) -> Vec<(usize, usize)> {
    let same = old.iter().zip(new).take_while(|(old, new)| old.key == new.key).count();
    let mut kept: Vec<(usize, usize)> = (0..same).map(|ix| (ix, ix)).collect();
    let places: HashMap<&SharedString, usize> =
        old.iter().enumerate().skip(same).map(|(ix, row)| (&row.key, ix)).collect();
    let both = new.iter().enumerate().skip(same);
    let both: Vec<_> = both.filter_map(|(ix, row)| Some((*places.get(&row.key)?, ix))).collect();
    // The longest increasing subsequence of the old places: `ends` has the row that ends the best one of
    // each length, and `before` what comes before a row in its own.
    let mut ends: Vec<usize> = Vec::new();
    let mut before = Vec::with_capacity(both.len());
    for (ix, (place, _)) in both.iter().enumerate() {
        let length = ends.partition_point(|end| both[*end].0 < *place);
        before.push(length.checked_sub(1).map(|shorter| ends[shorter]));
        match ends.get_mut(length) {
            Some(end) => *end = ix,
            None => ends.push(ix),
        }
    }
    let rest = std::iter::successors(ends.last().copied(), |ix| before[*ix]).map(|ix| both[ix]);
    kept.extend(rest.collect::<Vec<_>>().into_iter().rev());
    kept
}

/// The text of a row of an answer, and whether it streams.
fn answer_text(row: &Row) -> Option<(&Arc<str>, bool)> {
    match &row.kind {
        RowKind::Step(Step { kind: StepKind::Text { text, streaming }, .. }) => Some((text, *streaming)),
        _ => None,
    }
}

fn sync_payloads(payloads: &mut HashMap<String, LivePayload>, live: &LiveState) {
    payloads.retain(|id, _| live.tools.contains_key(id));
    for (id, run) in &live.tools {
        let result = run.result.as_ref().filter(|result| result.is_object());
        let Some(source) = result.or(run.partial_result.as_ref()) else { continue };
        if payloads.get(id).is_none_or(|known| !Arc::ptr_eq(&known.source, source)) {
            let payload = Arc::new(ToolPayload::from_live(&run.tool_name, source));
            let live = LivePayload { source: source.clone(), is_final: result.is_some(), payload };
            payloads.insert(id.clone(), live);
        }
    }
}
