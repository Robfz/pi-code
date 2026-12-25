//! The transcript as the rows of a list: a flat projection of the turns.
//!
//! A turn is as many rows as it shows things: its message, a line per step or group of steps, its final
//! text, its footer. What is folded away (a finished turn's work, a closed group) has no rows, and
//! opening it adds them.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{Pixels, SharedString, px};
use pi_code_client::live::LiveState;
use pi_code_client::protocol::{BashExecution, Content};
use pi_code_client::turns::{
    CallStatus, EntryView, Item, Step, StepKind, Turn, TurnStats, Turns, entry_view, fold_steps, group_steps,
    is_live, live_steps,
};
use pi_code_client::user_message::{UserMessage, pieces};

use crate::tools::{self, Part, PartView, ToolCall};

/// Between turns, and under a user message.
const TURN_GAP: Pixels = px(24.);
/// Around cards.
const CARD_GAP: Pixels = px(12.);
/// Beside a step line.
const STEP_GAP: Pixels = px(4.);

/// How much of a message is shown, in bytes, until the reader opens the rest. It follows in rows as long.
pub const MESSAGE_PIECE: usize = 8_000;

/// A failed `!` command's output is open unless it is longer.
const SHORT_OUTPUT: usize = 12;

pub struct Row {
    /// The same for a block that streams and once it is committed, so its view and height survive that.
    pub key: SharedString,
    pub kind: RowKind,
    /// Whether what it opens is shown; None when it opens nothing.
    pub open: Option<bool>,
    /// The space above it.
    pub gap: Pixels,
    /// In an open exploration group.
    pub indented: bool,
    /// Changes whenever the row may have another height.
    pub version: u64,
}

pub enum RowKind {
    User {
        content: Content,
        /// Not committed yet.
        pending: bool,
    },
    /// More of the text of the long message in the row `message`.
    MoreOfUser {
        message: SharedString,
        text: SharedString,
        is_last: bool,
        pending: bool,
    },
    /// The work of a finished turn, whose steps follow while it is open.
    Worked {
        duration_ms: Option<f64>,
    },
    /// Exploration calls and the thinking between them, which follow while it is open.
    Group(Vec<Step>),
    Step(Step),
    /// A part of the body of the call above it.
    Part {
        view: Rc<dyn PartView>,
        is_first: bool,
        is_last: bool,
    },
    /// The files a finished turn changed.
    Files(Rc<TurnStats>),
    Footer {
        stats: Rc<TurnStats>,
        shows_duration: bool,
    },
    /// A `!` command that isn't committed yet.
    Bash {
        bash: BashExecution,
        running: bool,
    },
    LiveStatus,
    RunError(SharedString),
}

/// What decides the space between two rows.
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    User,
    MoreOfUser,
    Line,
    Text,
    Card,
    Files,
    /// Anything else that isn't a line.
    Block,
}

/// The space above a row of a turn, after the one before it.
fn gap(before: Option<Shape>, shape: Shape) -> Pixels {
    match (before, shape) {
        (_, Shape::MoreOfUser) => px(0.),
        (None | Some(Shape::User | Shape::MoreOfUser), _) | (_, Shape::User) => TURN_GAP,
        (_, Shape::Files) | (Some(Shape::Card), Shape::Text) | (Some(Shape::Text), Shape::Card) => CARD_GAP,
        (Some(Shape::Line), Shape::Line) => px(0.),
        _ => STEP_GAP,
    }
}

fn hash(value: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// What the rows are made from.
pub struct Projection<'a> {
    pub turns: &'a Turns,
    pub live: &'a LiveState,
    /// The conversation's folder.
    pub cwd: &'a str,
    /// Whether what is under a key is open: as the reader left it, else as said.
    pub is_open: &'a dyn Fn(&str, bool) -> bool,
    pub call: &'a dyn Fn(&Step) -> ToolCall,
}

impl Projection<'_> {
    /// How many turns are shown. A pending user message starts one, and the last has what is in flight,
    /// so there is always one.
    pub fn turn_count(&self) -> usize {
        self.turns.len() + usize::from(self.live.pending_user.is_some() || self.turns.is_empty())
    }

    /// The rows of the turn at `ix`.
    pub fn turn(&self, ix: usize) -> Vec<Row> {
        let mut rows = Rows::default();
        let turn = self.turns.get(ix);
        let is_last = ix + 1 == self.turn_count();
        if let Some((turn, content)) = turn.and_then(|turn| Some((turn, turn.user()?))) {
            self.push_message(turn.id.clone().into(), content.clone(), false, &mut rows);
        } else if let Some(message) = self.live.pending_user.as_ref().filter(|_| turn.is_none()) {
            let content = message.get("content").cloned().unwrap_or_default();
            let content = serde_json::from_value(content).unwrap_or_default();
            self.push_message("pending".into(), content, true, &mut rows);
        }
        if is_last && is_live(self.live) {
            let in_flight = live_steps(self.live, self.turns);
            let committed = turn.map_or(&[][..], |turn| &turn.steps);
            self.push_steps(committed.iter().chain(&in_flight), &mut rows);
        } else if let Some(turn) = turn {
            // Runs without a call can outlive the live turn.
            let in_flight = if is_last { live_steps(self.live, self.turns) } else { Vec::new() };
            self.push_finished(turn, in_flight, &mut rows);
        }
        rows.rows
    }

    fn push_message(&self, key: SharedString, content: Content, pending: bool, rows: &mut Rows) {
        let text = content.text();
        let is_open = text.len() > MESSAGE_PIECE && (self.is_open)(&message_text_key(&key), false);
        let row = Row::new(key.clone(), RowKind::User { content, pending });
        rows.push(row.version(hash(is_open)), Shape::User);
        if !is_open {
            return;
        }
        let pieces = pieces(UserMessage::split(&text).body, MESSAGE_PIECE);
        for (ix, text) in pieces.iter().enumerate().skip(1) {
            let is_last = ix + 1 == pieces.len();
            let kind = RowKind::MoreOfUser {
                message: key.clone(),
                text: (*text).to_owned().into(),
                is_last,
                pending,
            };
            rows.push(Row::new(format!("{key}:text:{ix}"), kind), Shape::MoreOfUser);
        }
    }

    /// A turn that is over: its work folded, then its final text and what it amounts to.
    fn push_finished(&self, turn: &Turn, in_flight: Vec<Step>, rows: &mut Rows) {
        let steps: Vec<Step> = turn.steps.iter().cloned().chain(in_flight).collect();
        let (work, rest) = fold_steps(&steps);
        let stats = Rc::new(turn.stats(self.cwd));
        let has_work = !work.is_empty();
        if has_work {
            let key = format!("{}:worked", turn.id);
            let is_open = (self.is_open)(&key, false);
            let kind = RowKind::Worked { duration_ms: stats.duration_ms };
            rows.push(Row::new(key, kind).open(is_open), Shape::Line);
            if is_open {
                self.push_steps(work, rows);
            }
        }
        for step in rest {
            self.push_step(step, false, rows);
        }
        if turn.has_answer() {
            if !stats.files.is_empty() {
                let row = Row::new(format!("{}:files", turn.id), RowKind::Files(stats.clone()));
                rows.push(row.version(hash(stats.files.len())), Shape::Files);
            }
            let kind = RowKind::Footer { stats, shows_duration: !has_work };
            rows.push(Row::new(format!("{}:footer", turn.id), kind), Shape::Block);
        }
    }

    /// The steps, exploration grouped.
    fn push_steps<'s>(&self, steps: impl IntoIterator<Item = &'s Step>, rows: &mut Rows) {
        let has_failed = |id: &str| self.turns.status(self.live, id, false) == CallStatus::Failed;
        for item in group_steps(steps, has_failed) {
            let steps = match item {
                Item::Step(step) => {
                    self.push_step(step, false, rows);
                    continue;
                }
                Item::Group(steps) => steps,
            };
            // The first call's, so the group stays as the reader left it while it grows.
            let key = format!("group:{}", steps[0].key);
            let is_open = (self.is_open)(&key, false);
            let kind = RowKind::Group(steps.iter().map(|step| (*step).clone()).collect());
            // Closed, it has a button for each call that waits for the user.
            let reviews = steps.iter().filter(|step| self.live.curator.contains_key(&*step.key)).count();
            let version = hash(if is_open { 0 } else { reviews });
            rows.push(Row::new(key, kind).open(is_open).version(version), Shape::Line);
            if is_open {
                for step in steps {
                    self.push_step(step, true, rows);
                }
            }
        }
    }

    fn push_step(&self, step: &Step, indented: bool, rows: &mut Rows) {
        let mut row = Row::new(step.key.clone(), RowKind::Step(step.clone()));
        let mut parts = Vec::new();
        let shape = match &step.kind {
            StepKind::Text { text, .. } => {
                row = row.version(hash(text.len()));
                Shape::Text
            }
            StepKind::Thinking(thinking) => {
                if !thinking.redacted {
                    row = row.open((self.is_open)(&step.key, false));
                }
                let has_preview = thinking.live && !thinking.text.trim().is_empty();
                row.version = match row.open {
                    Some(true) => hash(thinking.text.len()),
                    _ => hash(has_preview),
                };
                Shape::Line
            }
            StepKind::Tool(_) => {
                let call = (self.call)(step);
                let renderer = tools::renderer(&call.name);
                if renderer.is_card(&call) {
                    row.version = 1;
                    Shape::Card
                } else {
                    if call.has_body() {
                        let running = call.status.is_active() && renderer.opens_while_running();
                        row = row.open((self.is_open)(&step.key, running));
                    }
                    let is_open = row.open == Some(true);
                    row.version = call_version(&call, is_open && !renderer.has_parts());
                    if is_open && renderer.has_parts() {
                        let is_open = |part: &str| (self.is_open)(&format!("{}:{part}", step.key), false);
                        parts = renderer.parts(&call, &is_open);
                    }
                    Shape::Line
                }
            }
            StepKind::Stop(_) => Shape::Block,
            StepKind::Entry(entry) => {
                let is_open = |default: bool| (self.is_open)(&step.key, default);
                row.open = match entry_view(entry) {
                    Some(EntryView::Bash(bash)) => bash_opens(bash, false).map(is_open),
                    Some(EntryView::Compaction { .. } | EntryView::BranchSummary { .. }) => {
                        Some(is_open(false))
                    }
                    _ => None,
                };
                Shape::Block
            }
        };
        row.indented = indented;
        rows.push(row, shape);
        let count = parts.len();
        for (ix, Part { name, version, view }) in parts.into_iter().enumerate() {
            let (is_first, is_last) = (ix == 0, ix + 1 == count);
            let kind = RowKind::Part { view, is_first, is_last };
            let row = Row::new(format!("{}:{name}", step.key), kind);
            rows.push(row.version(hash((version, is_first, is_last))), Shape::Line);
        }
    }

    /// What follows the turns: `!` commands in flight, what the agent is doing, and why it stopped.
    pub fn end(&self, is_first: bool) -> Vec<Row> {
        let mut rows = Rows { last: (!is_first).then_some(Shape::Block), ..Default::default() };
        for (id, run) in &self.live.bash {
            let number = |key: &str| run.done.as_ref()?.get(key)?.as_i64();
            let flag =
                |key: &str| run.done.as_ref().and_then(|done| done.get(key)?.as_bool()).unwrap_or(false);
            let bash = BashExecution {
                command: run.command.as_str().into(),
                output: run.output.as_str().into(),
                exit_code: number("exitCode"),
                cancelled: flag("cancelled"),
                truncated: flag("truncated"),
                full_output_path: None,
                exclude_from_context: run.exclude_from_context == Some(true),
            };
            let running = run.done.is_none();
            let open = bash_opens(&bash, running).map(|default| (self.is_open)(id, default));
            let version = hash((open, run.output.len()));
            let row = Row { open, ..Row::new(id.clone(), RowKind::Bash { bash, running }) };
            rows.push(row.version(version), Shape::Block);
        }
        if self.turns.activity(self.live).is_some_and(|activity| !activity.shown_by_row) {
            rows.push(Row::new("live-status", RowKind::LiveStatus), Shape::Block);
        }
        if let Some(error) = self.run_error() {
            let version = hash(&error);
            rows.push(Row::new("run-error", RowKind::RunError(error)).version(version), Shape::Block);
        }
        rows.rows
    }

    /// The error of a run that failed outside an answer, whose own error is a step.
    fn run_error(&self) -> Option<SharedString> {
        let run = &self.live.run;
        let error = run.last_error.as_ref().filter(|_| !run.active)?;
        let answer = self.turns.last_answer();
        let is_shown = answer.is_some_and(|answer| answer.error_message.as_ref() == Some(error));
        (!is_shown).then(|| error.clone().into())
    }
}

/// Whether a `!` command's output is open by default; None without any.
fn bash_opens(bash: &BashExecution, running: bool) -> Option<bool> {
    let output = bash.output.trim_end_matches('\n');
    let has_failed = bash.cancelled || bash.exit_code.is_some_and(|code| code != 0);
    let is_short = || output.lines().count() <= SHORT_OUTPUT;
    (!output.is_empty() || bash.truncated).then(|| running || has_failed && is_short())
}

/// What a call's height depends on.
fn call_version(call: &ToolCall, is_open: bool) -> u64 {
    if !is_open {
        return hash(call.curator_url.is_some());
    }
    let payload = call.result.as_ref().or(call.partial.as_ref());
    let waits = call.curator_url.is_some();
    let args = call.args_text.as_ref().map(|text| text.len());
    // The payload is replaced, never changed.
    hash((call.status.is_active(), waits, args, payload.map(Arc::as_ptr)))
}

/// What the whole text of the message in the row `message` is open under.
pub fn message_text_key(message: &SharedString) -> SharedString {
    format!("{message}:text").into()
}

impl Row {
    fn new(key: impl Into<SharedString>, kind: RowKind) -> Self {
        Self { key: key.into(), kind, open: None, gap: px(0.), indented: false, version: 0 }
    }

    fn open(mut self, is_open: bool) -> Self {
        self.open = Some(is_open);
        self
    }

    fn version(mut self, version: u64) -> Self {
        self.version = version;
        self
    }

    /// Whether it is something the agent or the user said or did, not a summary of it.
    pub fn is_content(&self) -> bool {
        !matches!(
            self.kind,
            RowKind::Worked { .. } | RowKind::Files(_) | RowKind::Footer { .. } | RowKind::LiveStatus
        )
    }
}

#[derive(Default)]
struct Rows {
    rows: Vec<Row>,
    last: Option<Shape>,
}

impl Rows {
    fn push(&mut self, mut row: Row, shape: Shape) {
        row.gap = gap(self.last, shape);
        row.version = hash((row.version, row.open, f32::from(row.gap).to_bits(), row.indented));
        self.last = Some(shape);
        self.rows.push(row);
    }
}
