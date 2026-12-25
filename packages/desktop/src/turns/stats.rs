//! What a turn took and changed: a port of `turnStats` in `store/turns.ts`.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use indexmap::IndexMap;
use serde_json::Value;

use super::grouping::work_end;
use super::{Step, StepKind, Turn};
use crate::patch::{self, line_count};
use crate::paths::{arg_path, cwd_relative};
use crate::protocol::{Block, EntryBody, Message};
use crate::tool_result::{SPAWN_TOOL, subagent_cost};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct FileCounts {
    pub additions: usize,
    pub deletions: usize,
}

/// A file a turn changed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TurnFile {
    /// Relative to the conversation's folder when inside it.
    pub path: String,
    pub counts: FileCounts,
    /// Only `write` touched it: a new file or a replaced one, which pi doesn't say.
    pub written: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnStats {
    /// From the user message to the end of the last answer.
    pub duration_ms: Option<f64>,
    /// Of the answers and of the subagents, in dollars.
    pub cost: f64,
    /// The files successful `edit` and `write` calls changed, in the order first changed.
    pub files: Vec<TurnFile>,
    /// The texts after the last thinking or tool step, a blank line apart.
    pub final_text: Option<Arc<str>>,
}

impl TurnStats {
    pub fn counts(&self) -> FileCounts {
        self.files.iter().fold(FileCounts::default(), |total, file| FileCounts {
            additions: total.additions + file.counts.additions,
            deletions: total.deletions + file.counts.deletions,
        })
    }
}

fn final_text(steps: &[Step]) -> Option<Arc<str>> {
    let texts = steps[work_end(steps)..].iter().filter_map(|step| match &step.kind {
        StepKind::Text { text, .. } => Some(text),
        _ => None,
    });
    match texts.collect::<Vec<_>>()[..] {
        [] => None,
        [text] => Some(text.clone()),
        ref texts => Some(texts.iter().map(|text| &***text).collect::<Vec<_>>().join("\n\n").into()),
    }
}

impl Turn {
    /// `cwd` makes the paths relative, so a file given by absolute and by relative path counts once.
    pub fn stats(&self, cwd: &str) -> Rc<TurnStats> {
        let mut kept = self.stats.borrow_mut();
        if let Some((_, stats)) = kept.as_ref().filter(|(of, _)| **of == *cwd) {
            return stats.clone();
        }
        let stats = Rc::new(self.count(cwd));
        *kept = Some((cwd.into(), stats.clone()));
        stats
    }

    fn count(&self, cwd: &str) -> TurnStats {
        let mut stats = TurnStats { final_text: final_text(&self.steps), ..Default::default() };
        let mut calls: HashMap<&str, &Value> = HashMap::new();
        let mut files: IndexMap<String, TurnFile> = IndexMap::new();
        for entry in &self.entries {
            match &entry.body {
                EntryBody::Message { message: Message::Assistant(message) } => {
                    stats.cost += message.cost;
                    for block in &message.content.0 {
                        if let Block::ToolCall { id, arguments, .. } = block {
                            calls.insert(id, arguments);
                        }
                    }
                }
                EntryBody::Message { message: Message::ToolResult(result) } => {
                    let details = result.payload.details();
                    if result.tool_name == SPAWN_TOOL {
                        stats.cost += details.map_or(0., subagent_cost);
                    }
                    let written = match result.tool_name.as_str() {
                        "write" => true,
                        "edit" => false,
                        _ => continue,
                    };
                    let args = calls.get(&*result.tool_call_id);
                    let Some((args, path)) = args.and_then(|args| Some((args, arg_path(args)?))) else {
                        continue;
                    };
                    if result.is_error {
                        continue;
                    }
                    let path = cwd_relative(path, cwd);
                    let file = files.entry(path.to_owned()).or_insert_with(|| TurnFile {
                        path: path.to_owned(),
                        counts: FileCounts::default(),
                        written: true,
                    });
                    if written {
                        let content = args.get("content").and_then(Value::as_str);
                        file.counts.additions += content.map_or(0, line_count);
                    } else {
                        file.written = false;
                        let patch = details.and_then(|details| details.get("patch")?.as_str());
                        let counts = patch.map(patch::count_lines).unwrap_or_default();
                        file.counts.additions += counts.additions;
                        file.counts.deletions += counts.deletions;
                    }
                }
                _ => {}
            }
        }
        stats.files = files.into_values().collect();
        let asked_at = self.user_message().and_then(|(_, timestamp)| timestamp);
        let answered_at = self
            .assistant_messages()
            .next_back()
            .and_then(|answer| Some(answer.timestamp? + answer.duration_ms.unwrap_or(0.)));
        stats.duration_ms = asked_at.zip(answered_at).map(|(asked, answered)| answered - asked);
        stats
    }
}
