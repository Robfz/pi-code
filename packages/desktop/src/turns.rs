//! The transcript as turns, without UI: a port of the web client's `store/turns.ts` and of what
//! builds on it. The active branch is split at each user message; each turn is a list of steps.

mod grouping;
mod live_steps;
mod stats;
mod status;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use serde_json::Value;

use crate::live::thinking_key;
use crate::protocol::{
    AssistantMessage, BashExecution, Block, Content, CustomMessage, Entry, EntryBody, Message, ToolResult,
};
use crate::session::Session;

pub use grouping::{Item, fold_steps, group_count_label, group_steps};
pub use live_steps::{is_live, live_steps};
pub use stats::{FileCounts, TurnFile, TurnStats};
pub use status::{Activity, ActivityKind, CallStatus};

/// One thing a turn shows.
#[derive(Clone, Debug)]
pub struct Step {
    /// Shared by a block's streaming and committed forms; a tool call's is its id.
    pub key: Arc<str>,
    pub kind: StepKind,
}

#[derive(Clone, Debug)]
pub enum StepKind {
    /// Text of the assistant, never blank.
    Text {
        text: Arc<str>,
        streaming: bool,
    },
    Thinking(Thinking),
    Tool(ToolStep),
    Stop(Stop),
    /// Any other entry the transcript shows (`entry_view`).
    Entry(Arc<Entry>),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Thinking {
    pub text: Arc<str>,
    pub redacted: bool,
    /// A streaming block that isn't done.
    pub live: bool,
    /// How long it took, for a block that isn't committed. That of a committed one is in
    /// `LiveState::thinking_ms`, under the step's key.
    pub duration_ms: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolStep {
    pub name: Arc<str>,
    /// Null until the call's arguments are complete.
    pub args: Arc<Value>,
    /// The raw arguments, while the assistant streams them.
    pub args_text: Option<Arc<str>>,
}

/// Why the assistant stopped short.
#[derive(Clone, Debug, PartialEq)]
pub enum Stop {
    Error(Arc<str>),
    Aborted,
    /// At the limit of output tokens.
    Truncated,
}

/// How the transcript shows an entry that is neither a user message, an answer nor a tool result.
#[derive(Clone, Copy, Debug)]
pub enum EntryView<'a> {
    Bash(&'a BashExecution),
    Custom(&'a CustomMessage),
    Compaction { tokens_before: f64, summary: &'a Arc<str> },
    BranchSummary { summary: &'a Arc<str> },
    ModelChange { provider: &'a str, model_id: &'a str },
    ThinkingLevel { level: &'a str },
}

/// None for the entries the transcript doesn't show on their own.
pub fn entry_view(entry: &Entry) -> Option<EntryView<'_>> {
    Some(match &entry.body {
        EntryBody::Message { message: Message::BashExecution(bash) } => EntryView::Bash(bash),
        EntryBody::Message { message: Message::Custom(custom) } | EntryBody::CustomMessage(custom) => {
            return custom.display.then_some(EntryView::Custom(custom));
        }
        EntryBody::Message { message: Message::CompactionSummary { summary, tokens_before } }
        | EntryBody::Compaction { summary, tokens_before } => {
            EntryView::Compaction { tokens_before: *tokens_before, summary }
        }
        EntryBody::Message { message: Message::BranchSummary { summary } }
        | EntryBody::BranchSummary { summary } => EntryView::BranchSummary { summary },
        EntryBody::ModelChange { provider, model_id } => EntryView::ModelChange { provider, model_id },
        EntryBody::ThinkingLevelChange { thinking_level } => {
            EntryView::ThinkingLevel { level: thinking_level }
        }
        EntryBody::Message { .. } | EntryBody::Other => return None,
    })
}

/// The key of a text or thinking block, streaming or committed.
fn block_key(timestamp: Option<f64>, index: u32) -> Arc<str> {
    timestamp.map_or_else(|| format!("live:{index}"), |timestamp| thinking_key(timestamp, index)).into()
}

fn assistant_steps(entry_id: &str, message: &AssistantMessage) -> Vec<Step> {
    let mut steps = Vec::new();
    for (index, block) in message.content.0.iter().enumerate() {
        let (key, kind) = match block {
            Block::Text { text } if !text.trim().is_empty() => {
                (None, StepKind::Text { text: text.clone(), streaming: false })
            }
            Block::Thinking { thinking, redacted } if *redacted || !thinking.trim().is_empty() => {
                let thinking = Thinking { text: thinking.clone(), redacted: *redacted, ..Default::default() };
                (None, StepKind::Thinking(thinking))
            }
            Block::ToolCall { id, name, arguments } => {
                let call = ToolStep { name: name.clone(), args: arguments.clone(), args_text: None };
                (Some(id.clone()), StepKind::Tool(call))
            }
            _ => continue,
        };
        steps.push(Step { key: key.unwrap_or_else(|| block_key(message.timestamp, index as u32)), kind });
    }
    let stop = match message.effective_stop_reason() {
        "error" => {
            let error = message.error_message.as_deref().unwrap_or("The model returned an error");
            Stop::Error(error.into())
        }
        "aborted" => Stop::Aborted,
        "length" => Stop::Truncated,
        _ => return steps,
    };
    steps.push(Step { key: format!("{entry_id}:stop").into(), kind: StepKind::Stop(stop) });
    steps
}

fn entry_steps(entry: &Arc<Entry>) -> Vec<Step> {
    match &entry.body {
        EntryBody::Message { message: Message::Assistant(message) } => assistant_steps(&entry.id, message),
        _ if entry_view(entry).is_some() => {
            vec![Step { key: entry.id.as_str().into(), kind: StepKind::Entry(entry.clone()) }]
        }
        _ => Vec::new(),
    }
}

#[derive(Debug)]
pub struct Turn {
    /// The user entry's id; "start" for what comes before the first user message.
    pub id: Arc<str>,
    /// The entry of its user message.
    user: Option<Arc<Entry>>,
    /// The turn's entries after its user message.
    entries: Vec<Arc<Entry>>,
    pub steps: Vec<Step>,
    /// What its entries amount to in the folder it was asked for, until more come.
    stats: RefCell<Option<(Box<str>, Rc<TurnStats>)>>,
}

impl Turn {
    pub fn user(&self) -> Option<&Content> {
        self.user_message().map(|(content, _)| content)
    }

    fn user_message(&self) -> Option<(&Content, Option<f64>)> {
        match &self.user.as_ref()?.body {
            EntryBody::Message { message: Message::User { content, timestamp } } => {
                Some((content, *timestamp))
            }
            _ => None,
        }
    }

    fn assistant_messages(&self) -> impl DoubleEndedIterator<Item = &AssistantMessage> {
        self.entries.iter().filter_map(|entry| match &entry.body {
            EntryBody::Message { message: Message::Assistant(message) } => Some(message),
            _ => None,
        })
    }

    pub fn has_answer(&self) -> bool {
        self.assistant_messages().next().is_some()
    }

    fn push(&mut self, entry: &Arc<Entry>) {
        self.stats.take();
        self.entries.push(entry.clone());
        // The composer shows the settings a session starts with.
        let is_setting = matches!(
            entry_view(entry),
            Some(EntryView::ModelChange { .. } | EntryView::ThinkingLevel { .. })
        );
        if self.user.is_some() || !is_setting {
            self.steps.extend(entry_steps(entry));
        }
    }
}

/// What `Turns::sync` changed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Changed {
    /// The first turn that isn't as it was, or the number of turns.
    pub from: usize,
    /// Another branch is shown, or another transcript.
    pub rebuilt: bool,
}

/// The turns of a session's active branch, brought up to it as it grows.
#[derive(Default)]
pub struct Turns {
    turns: Vec<Turn>,
    /// The entries the turns were built from.
    branch: Vec<Arc<Entry>>,
    /// The turn of each tool call on the branch.
    calls: HashMap<Arc<str>, usize>,
    /// The entries of the tool results on every branch, by call.
    results: HashMap<Arc<str>, Arc<Entry>>,
    /// How many of the transcript's entries `results` covers, and the last of them.
    read: (usize, String),
}

impl std::ops::Deref for Turns {
    type Target = [Turn];

    fn deref(&self) -> &[Turn] {
        &self.turns
    }
}

impl Turns {
    pub fn sync(&mut self, session: &Session) -> Changed {
        let branch = session.active_branch();
        let grew = branch.len() >= self.branch.len()
            && self.branch.iter().zip(&branch).all(|(old, new)| old.id == new.id);
        if !grew {
            *self = Self::default();
        }
        let mut from = self.turns.len();
        for entry in &branch[self.branch.len()..] {
            self.push(entry);
            from = from.min(self.turns.len() - 1);
        }
        Changed { from: from.min(self.read_results(session)), rebuilt: !grew }
    }

    fn push(&mut self, entry: &Arc<Entry>) {
        self.branch.push(entry.clone());
        let new_turn = |id: &str, user| Turn {
            id: id.into(),
            user,
            entries: Vec::new(),
            steps: Vec::new(),
            stats: RefCell::default(),
        };
        if let EntryBody::Message { message: Message::User { .. } } = &entry.body {
            self.turns.push(new_turn(&entry.id, Some(entry.clone())));
            return;
        }
        if self.turns.is_empty() {
            self.turns.push(new_turn("start", None));
        }
        let ix = self.turns.len() - 1;
        let turn = &mut self.turns[ix];
        let old = turn.steps.len();
        turn.push(entry);
        for step in &turn.steps[old..] {
            if let StepKind::Tool(_) = step.kind {
                self.calls.insert(step.key.clone(), ix);
            }
        }
    }

    /// Reads the tool results among the new entries. Returns the first turn with a call they answer.
    fn read_results(&mut self, session: &Session) -> usize {
        let entries = &session.transcript.entries;
        let (count, last) = &self.read;
        let is_read = *count == 0 || entries.get(count - 1).is_some_and(|entry| entry.id == *last);
        let mut from = self.turns.len();
        for entry in &entries[if is_read { *count } else { 0 }..] {
            if let EntryBody::Message { message: Message::ToolResult(result) } = &entry.body {
                from = from.min(self.turn_of(&result.tool_call_id).unwrap_or(from));
                self.results.insert(result.tool_call_id.clone(), entry.clone());
            }
        }
        self.read = (entries.len(), entries.last().map(|entry| entry.id.clone()).unwrap_or_default());
        from
    }

    /// The turn of a tool call on the branch.
    pub fn turn_of(&self, call: &str) -> Option<usize> {
        self.calls.get(call).copied()
    }

    /// A tool call's committed result.
    pub fn result(&self, call: &str) -> Option<&ToolResult> {
        match &self.results.get(call)?.body {
            EntryBody::Message { message: Message::ToolResult(result) } => Some(result),
            _ => None,
        }
    }

    /// The last answer on the branch.
    pub fn last_answer(&self) -> Option<&AssistantMessage> {
        self.turns.iter().rev().find_map(|turn| turn.assistant_messages().next_back())
    }
}

#[cfg(test)]
mod tests;
