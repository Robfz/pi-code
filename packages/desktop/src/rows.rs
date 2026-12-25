//! The transcript as list rows: one per user message, text or thinking block, tool call and note.

use std::collections::HashMap;

use gpui_kit::SharedString;
use pi_code_client::live::{LiveState, StreamingBlock, ToolStatus, thinking_key};
use pi_code_client::protocol::{Block, Content, Entry, EntryBody, Message};
use pi_code_client::user_message::UserMessage;
use serde_json::Value;

/// Longest text shown of a tool or the user, in bytes.
const MAX_OUTPUT: usize = 20_000;

#[derive(Clone)]
pub enum RowKind {
    User { text: SharedString, images: usize },
    Text { text: SharedString },
    Thinking { text: SharedString, live: bool },
    Tool { name: SharedString, summary: SharedString, args: SharedString },
    Bash { command: SharedString, output: SharedString, failed: bool },
    Error { text: SharedString },
    Note { text: SharedString },
}

#[derive(Clone)]
pub struct Row {
    /// Shared by a block's streaming and committed forms, so its view survives the commit.
    pub key: SharedString,
    pub kind: RowKind,
}

impl Row {
    fn new(key: impl Into<SharedString>, kind: RowKind) -> Self {
        Self { key: key.into(), kind }
    }

    /// Changes whenever the row may look (and measure) different under the same key.
    pub fn version(&self) -> (usize, usize) {
        match &self.kind {
            RowKind::User { text, images } => (text.len(), *images),
            RowKind::Text { text } | RowKind::Error { text } | RowKind::Note { text } => (text.len(), 0),
            RowKind::Thinking { text, live } => (text.len(), usize::from(*live)),
            RowKind::Tool { summary, args, .. } => (summary.len(), args.len()),
            RowKind::Bash { output, failed, .. } => (output.len(), usize::from(*failed)),
        }
    }
}

/// A tool call's outcome, from its committed result or its live run.
#[derive(Clone)]
pub struct ToolOutcome {
    pub status: ToolStatus,
    pub output: SharedString,
    pub patch: Option<SharedString>,
    pub images: usize,
    pub duration_ms: Option<f64>,
}

fn clip(text: &str) -> SharedString {
    if text.len() <= MAX_OUTPUT {
        return text.to_owned().into();
    }
    let end = text.floor_char_boundary(MAX_OUTPUT);
    format!("{}\n… {} more bytes", &text[..end], text.len() - end).into()
}

fn tool_row(id: &str, name: &str, args: &Value) -> Row {
    const SUMMARY_KEYS: [&str; 9] =
        ["command", "path", "file_path", "pattern", "query", "url", "task", "agent", "description"];
    let summary = SUMMARY_KEYS
        .iter()
        .find_map(|key| args.get(key).and_then(Value::as_str))
        .and_then(|text| text.lines().next())
        .unwrap_or_default()
        .to_owned();
    let pretty = serde_json::to_string_pretty(args).unwrap_or_default();
    let kind = RowKind::Tool { name: name.to_owned().into(), summary: summary.into(), args: clip(&pretty) };
    Row::new(id.to_owned(), kind)
}

/// The attached files come before what was typed, so each is clipped on its own.
fn clip_user(text: String) -> SharedString {
    if text.len() <= MAX_OUTPUT {
        return text.into();
    }
    let (files, typed) = text.split_at(text.len() - UserMessage::split(&text).body.len());
    if files.is_empty() { clip(typed) } else { format!("{}\n{}", clip(files).trim_end(), clip(typed)).into() }
}

fn user_row(key: &str, content: &Content) -> Row {
    let text = clip_user(content.text());
    Row::new(key.to_owned(), RowKind::User { text, images: content.images() })
}

/// Appends the rows of one committed entry, and records the tool result it may hold.
pub fn push_entry(entry: &Entry, rows: &mut Vec<Row>, results: &mut HashMap<String, ToolOutcome>) {
    let key = &entry.id;
    let mut note = |text: String| rows.push(Row::new(key.clone(), RowKind::Note { text: text.into() }));
    match &entry.body {
        EntryBody::Message { message } => match message {
            Message::User { content } => rows.push(user_row(key, content)),
            Message::Assistant(message) => {
                for (index, block) in message.content.0.iter().enumerate() {
                    let block_key = match message.timestamp {
                        Some(timestamp) => thinking_key(timestamp, index as u32),
                        None => format!("{key}:{index}"),
                    };
                    match block {
                        Block::Text { text } if !text.trim().is_empty() => {
                            rows.push(Row::new(block_key, RowKind::Text { text: text.clone().into() }));
                        }
                        Block::Thinking { thinking, redacted }
                            if *redacted || !thinking.trim().is_empty() =>
                        {
                            let text = if *redacted { "(redacted)" } else { thinking.as_str() };
                            let kind = RowKind::Thinking { text: text.to_owned().into(), live: false };
                            rows.push(Row::new(block_key, kind));
                        }
                        Block::ToolCall { id, name, arguments } => rows.push(tool_row(id, name, arguments)),
                        _ => {}
                    }
                }
                let text = match message.effective_stop_reason() {
                    "error" => message.error_message.clone().unwrap_or_else(|| "Unknown error".into()),
                    "aborted" => "Aborted".into(),
                    "length" => "Truncated: the output token limit was reached".into(),
                    _ => return,
                };
                rows.push(Row::new(format!("{key}:stop"), RowKind::Error { text: text.into() }));
            }
            Message::ToolResult { tool_call_id, content, details, is_error, duration_ms, .. } => {
                let outcome = ToolOutcome {
                    status: if *is_error { ToolStatus::Error } else { ToolStatus::Done },
                    output: clip(&content.text()),
                    patch: details.patch.as_deref().map(clip),
                    images: content.images(),
                    duration_ms: *duration_ms,
                };
                results.insert(tool_call_id.clone(), outcome);
            }
            Message::BashExecution { command, output, exit_code, .. } => {
                let failed = exit_code.is_some_and(|code| code != 0);
                let kind = RowKind::Bash { command: command.clone().into(), output: clip(output), failed };
                rows.push(Row::new(key.clone(), kind));
            }
            Message::Custom { custom_type, content, display: true } => {
                note(format!("{custom_type}: {}", content.text()));
            }
            Message::CompactionSummary { summary, tokens_before } => {
                note(format!("Compacted from {tokens_before} tokens\n{summary}"));
            }
            Message::BranchSummary { summary } => note(format!("Branch summary\n{summary}")),
            Message::Custom { .. } | Message::Other => {}
        },
        EntryBody::CustomMessage { custom_type, content, display: true } => {
            note(format!("{custom_type}: {}", content.text()));
        }
        EntryBody::Compaction { summary, tokens_before } => {
            note(format!("Compacted from {tokens_before} tokens\n{summary}"));
        }
        EntryBody::BranchSummary { summary } => note(format!("Branch summary\n{summary}")),
        // The starting model and thinking level are in the header.
        EntryBody::ModelChange { provider, model_id } if !rows.is_empty() => {
            rows.push(Row::new(
                key.clone(),
                RowKind::Note { text: format!("Model: {provider}/{model_id}").into() },
            ));
        }
        EntryBody::ThinkingLevelChange { thinking_level } if !rows.is_empty() => {
            rows.push(Row::new(
                key.clone(),
                RowKind::Note { text: format!("Thinking: {thinking_level}").into() },
            ));
        }
        _ => {}
    }
}

/// The rows after the committed ones: the pending user message, the streaming blocks, `!` runs.
/// Live tools whose call is committed already show in that call's row.
pub fn live_rows(live: &LiveState) -> Vec<Row> {
    let mut rows = Vec::new();
    if let Some(message) = &live.pending_user {
        let content = message.get("content").cloned().unwrap_or_default();
        rows.push(user_row("pending", &serde_json::from_value(content).unwrap_or_default()));
    }
    if let Some(message) = &live.streaming {
        for (index, block) in &message.blocks {
            let key = message.timestamp.map_or_else(|| format!("live:{index}"), |t| thinking_key(t, *index));
            match block {
                StreamingBlock::Text { text, .. } if !text.trim().is_empty() => {
                    rows.push(Row::new(key, RowKind::Text { text: text.clone().into() }));
                }
                StreamingBlock::Thinking { text, done, .. } if !text.trim().is_empty() => {
                    rows.push(Row::new(key, RowKind::Thinking { text: text.clone().into(), live: !done }));
                }
                StreamingBlock::ToolCall { id, name, args_text, call, .. } => {
                    let key = if id.is_empty() { &key } else { id };
                    rows.push(match call {
                        Some(call) => tool_row(key, &call.name, &call.arguments),
                        None => {
                            let summary = format!("{} bytes of arguments", args_text.len()).into();
                            let kind =
                                RowKind::Tool { name: name.clone().into(), summary, args: clip(args_text) };
                            Row::new(key.clone(), kind)
                        }
                    });
                }
                _ => {}
            }
        }
    }
    for (id, run) in &live.bash {
        let kind =
            RowKind::Bash { command: run.command.clone().into(), output: clip(&run.output), failed: false };
        rows.push(Row::new(id.clone(), kind));
    }
    rows
}

/// The live outcome of a tool call that has no committed result yet.
pub fn live_outcome(live: &LiveState, id: &str) -> Option<ToolOutcome> {
    let run = live.tools.get(id)?;
    let result = run.result.as_ref().or(run.partial_result.as_ref());
    let content: Content = result
        .and_then(|r| r.get("content"))
        .and_then(|c| serde_json::from_value(c.clone()).ok())
        .unwrap_or_default();
    let patch = result.and_then(|r| r.pointer("/details/patch")).and_then(Value::as_str).map(clip);
    Some(ToolOutcome {
        status: run.status,
        output: clip(&content.text()),
        patch,
        images: content.images(),
        duration_ms: run.duration_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pi_code_client::user_message::format_file_block;

    #[test]
    fn long_user_messages_are_clipped() {
        let short = format!("{}Explain", format_file_block("a.ts", "x"));
        assert_eq!(clip_user(short.clone()), short);

        // What was typed stays in sight under a long file.
        let shown = clip_user(format!("{}Explain", format_file_block("a.ts", &"é".repeat(MAX_OUTPUT))));
        assert!(shown.len() < MAX_OUTPUT + 100);
        assert!(shown.starts_with("<file name=\"a.ts\"") && shown.ends_with(" more bytes\nExplain"));

        let shown = clip_user("x".repeat(MAX_OUTPUT + 7));
        assert_eq!(shown, format!("{}\n… 7 more bytes", "x".repeat(MAX_OUTPUT)));
    }
}
