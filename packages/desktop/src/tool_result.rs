//! What a tool returned, in the form its renderer reads, kept for as long as the conversation is open
//! or among the recent ones.
//!
//! - **Texts** are shared: the transcript's rows and the renderers hold the same allocation.
//! - **`details`** is JSON of any shape and size, and often repeats the output, a script or whole
//!   pages. Only what the renderers read is kept of it: `fields` lists that by tool, and
//!   `custom_fields` by type of extension message.
//! - **Images** are kept as the compressed bytes of the file, a quarter less than the base64 they come
//!   in. Pixels exist only for what is on screen (`views/images.rs`).

use std::borrow::Cow;
use std::sync::Arc;

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value, json};

use crate::protocol::Content;

/// The tool that runs subagents.
pub const SPAWN_TOOL: &str = "spawn";

/// The namespace tools of the MCP adapter: `mcp__<server>`.
pub const MCP_PREFIX: &str = "mcp__";

/// The fields kept of a tool's `details`, as paths that go through lists.
fn fields(tool: &str) -> &'static [&'static str] {
    match tool {
        "bash" => &["truncation.truncated", "fullOutputPath"],
        "edit" => &["patch"],
        // `messages` is cut down by `agent_messages`.
        SPAWN_TOOL => &[
            "mode",
            "name",
            "status",
            "error",
            "startedAt",
            "endedAt",
            "phases",
            "agents",
            "spawned",
            "logs",
            "results.agent",
            "results.agentSource",
            "results.task",
            "results.step",
            "results.exitCode",
            "results.stopReason",
            "results.errorMessage",
            "results.stderr",
            "results.durationMs",
            "results.model",
            "results.usage",
            "results.messages",
        ],
        "web_search" => &[
            "error",
            "phase",
            "progress",
            "totalResults",
            "summary.text",
            "curatedQueries.query",
            "curatedQueries.answer",
            "curatedQueries.error",
            "curatedQueries.sources.title",
            "curatedQueries.sources.url",
        ],
        "source_check" => &[
            "error",
            "phase",
            "progress",
            "sourceCount",
            "passageCount",
            "artifact.summary",
            "artifact.sources.title",
            "artifact.sources.url",
        ],
        "fetch_content" | "get_search_content" => {
            &["error", "phase", "progress", "title", "url", "truncated"]
        }
        "mcp" => &["server", "tool", "requestedTool"],
        _ if tool.starts_with(MCP_PREFIX) => fields("mcp"),
        _ => &[],
    }
}

/// The fields kept of the `details` of an extension's message.
fn custom_fields(custom_type: &str) -> &'static [&'static str] {
    match custom_type {
        "web-search-results" => &["queries", "totalResults"],
        "google-account" => &["available"],
        "mcp-ui-prompt" => &["server", "tool", "prompt"],
        "mcp-ui-intent" => &["server", "tool", "intent", "params"],
        "mcp-ui-context" => &["server", "tool"],
        "mcp-oauth-status" => &["status"],
        _ => &[],
    }
}

/// A copy of `value` with only the fields at `paths`.
fn pick(value: &Value, paths: &[&str]) -> Value {
    if paths.contains(&"") {
        return value.clone();
    }
    match value {
        Value::Array(items) => items.iter().map(|item| pick(item, paths)).collect(),
        Value::Object(fields) => {
            let mut picked = Map::new();
            for (key, value) in fields {
                let under = paths.iter().filter_map(|path| match path.strip_prefix(key.as_str())? {
                    "" => Some(""),
                    rest => rest.strip_prefix('.'),
                });
                let under: Vec<&str> = under.collect();
                match key.as_str() {
                    _ if under.is_empty() => continue,
                    "messages" => picked.insert(key.clone(), agent_messages(value)),
                    _ => picked.insert(key.clone(), pick(value, &under)),
                };
            }
            Value::Object(picked)
        }
        _ => Value::Null,
    }
}

/// What is shown of a subagent's conversation: its calls, how they went, and its last text. It has all
/// that the agent read and thought, sent again whole with every update.
fn agent_messages(messages: &Value) -> Value {
    fn parts(message: &Value) -> &[Value] {
        message["content"].as_array().map(Vec::as_slice).unwrap_or_default()
    }
    let messages = messages.as_array().map(Vec::as_slice).unwrap_or_default();
    let is_text =
        |part: &&Value| part["type"] == "text" && part["text"].as_str().is_some_and(|text| !text.is_empty());
    let is_last_text = {
        let answers = messages.iter().filter(|message| message["role"] == "assistant");
        let last = answers.flat_map(parts).rfind(is_text);
        move |part: &Value| last.is_some_and(|last| std::ptr::eq(last, part))
    };
    let shown = messages.iter().filter_map(|message| match message["role"].as_str()? {
        "assistant" => {
            let is_shown = |part: &&Value| part["type"] == "toolCall" || is_last_text(part);
            let content: Vec<&Value> = parts(message).iter().filter(is_shown).collect();
            (!content.is_empty()).then(|| json!({ "role": "assistant", "content": content }))
        }
        "toolResult" => {
            let tool = message["toolName"].as_str().unwrap_or_default();
            let mut result = pick(message, &["role", "toolCallId", "isError"]);
            // A line says why its call failed, or how much was found.
            if message["isError"] == true || ["grep", "find", "ls"].contains(&tool) {
                let texts: Vec<&Value> = parts(message).iter().filter(is_text).collect();
                result["content"] = json!(texts);
            }
            if let Some(details) = details(tool, &message["details"]) {
                result["details"] = details;
            }
            Some(result)
        }
        _ => None,
    });
    shown.collect()
}

/// What is kept of the `details` of a tool's result.
fn details(tool: &str, details: &Value) -> Option<Value> {
    let fields = fields(tool);
    (details.is_object() && !fields.is_empty()).then(|| pick(details, fields))
}

/// What is kept of the `details` of an extension's message.
pub(crate) fn custom_details(custom_type: &str, details: &Value) -> Value {
    pick(details, custom_fields(custom_type))
}

/// The content and `details` of a result, final or partial.
#[derive(Clone, Debug, Default)]
pub struct ToolPayload {
    pub content: Content,
    details: Option<Value>,
}

impl ToolPayload {
    pub fn new(tool: &str, content: Content, details: &Value) -> Self {
        Self { content, details: self::details(tool, details) }
    }

    /// From the result or partial result of a running call: `{ content, details }`.
    pub fn from_live(tool: &str, result: &Value) -> Self {
        let content = result.get("content").and_then(|content| Content::deserialize(content).ok());
        Self::new(tool, content.unwrap_or_default(), &result["details"])
    }

    /// The fields that `fields` lists. None for the tools without any.
    pub fn details(&self) -> Option<&Value> {
        self.details.as_ref()
    }
}

/// An image in a message or a tool result.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ImageData {
    pub mime_type: Arc<str>,
    /// The file's; empty when they can't be read.
    #[serde(rename = "data", deserialize_with = "from_base64")]
    pub bytes: Arc<[u8]>,
}

fn from_base64<'de, D: Deserializer<'de>>(d: D) -> Result<Arc<[u8]>, D::Error> {
    let data = Cow::<str>::deserialize(d)?;
    Ok(BASE64_STANDARD.decode(&*data).unwrap_or_default().into())
}

/// What the subagents in a `spawn` result's `details` cost so far.
pub fn subagent_cost(details: &Value) -> f64 {
    let results = details.get("results").and_then(Value::as_array);
    let cost = |result: &Value| result.pointer("/usage/cost").and_then(Value::as_f64);
    // Not `sum`, which starts from -0.
    results.into_iter().flatten().filter_map(cost).fold(0., |total, cost| total + cost)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Block, Message};
    use serde_json::json;

    fn payload(tool: &str, details: &Value) -> Arc<ToolPayload> {
        let message = json!({
            "role": "toolResult", "toolCallId": "c", "toolName": tool, "details": details,
            "content": [{ "type": "text", "text": "ok" }, { "type": "image", "mimeType": "image/png", "data": "AQID" }],
        });
        match serde_json::from_value(message).unwrap() {
            Message::ToolResult(result) => result.payload,
            _ => panic!("not a tool result"),
        }
    }

    #[test]
    fn only_what_is_read_of_details_is_kept() {
        let edit = json!({ "patch": "+a", "diff": "1 +a", "firstChangedLine": 1 });
        assert_eq!(payload("edit", &edit).details(), Some(&json!({ "patch": "+a" })));
        assert_eq!(payload("edit", &Value::Null).details(), None);
        assert_eq!(payload("read", &edit).details(), None);
        let mcp = json!({ "server": "docs", "tool": "get", "mcpResult": { "content": ["all of it again"] } });
        assert_eq!(payload("mcp__docs", &mcp).details(), Some(&json!({ "server": "docs", "tool": "get" })));
        let source = |more: Value| json!([{ "title": "A", "url": "https://a.example", "more": more }]);
        let artifact = json!({ "summary": "Yes", "sources": source(json!("text")), "passages": ["long"] });
        let mut kept =
            json!({ "sourceCount": 1, "artifact": { "summary": "Yes", "sources": source(json!(1)) } });
        kept["artifact"]["sources"][0].as_object_mut().unwrap().remove("more");
        let check = json!({ "sourceCount": 1, "artifact": artifact });
        assert_eq!(payload("source_check", &check).details(), Some(&kept));

        let live = json!({ "content": [{ "type": "text", "text": "so far" }], "details": edit });
        let live = ToolPayload::from_live("edit", &live);
        assert_eq!(live.details(), Some(&json!({ "patch": "+a" })));
        assert_eq!(&*live.content.text(), "so far");

        let details = json!({ "queries": ["a"], "queryProviders": [] });
        assert_eq!(custom_details("web-search-results", &details), json!({ "queries": ["a"] }));
        assert_eq!(custom_details("note", &details), json!({}));
    }

    #[test]
    fn a_subagents_conversation_is_kept_as_its_calls_and_its_last_text() {
        let text = |text: &str| json!({ "type": "text", "text": text });
        let call =
            |id: &str| json!({ "type": "toolCall", "id": id, "name": "read", "arguments": { "path": id } });
        let result = |id: &str, tool: &str, is_error: bool, details: Value| {
            json!({ "role": "toolResult", "toolCallId": id, "toolName": tool, "isError": is_error,
                "content": [text("out"), { "type": "image", "data": "AQID" }], "details": details })
        };
        let messages = json!([
            { "role": "user", "content": [text("The task")] },
            { "role": "assistant", "usage": {}, "content": [
                { "type": "thinking", "thinking": "Hm" }, text("Reading."), call("a"), call("b") ] },
            result("a", "read", false, Value::Null),
            result("b", "read", true, Value::Null),
            result("c", "grep", false, Value::Null),
            result("d", "edit", false, json!({ "patch": "+a", "diff": "+a" })),
            { "role": "assistant", "content": [text("Done.")] },
            { "role": "assistant", "content": [text("")] },
        ]);
        let details = json!({ "mode": "single", "agentScope": "user",
            "results": [{ "agent": "scout", "usage": { "cost": 0.5 }, "messages": messages }] });
        let kept = json!([
            { "role": "assistant", "content": [call("a"), call("b")] },
            { "role": "toolResult", "toolCallId": "a", "isError": false },
            { "role": "toolResult", "toolCallId": "b", "isError": true, "content": [text("out")] },
            { "role": "toolResult", "toolCallId": "c", "isError": false, "content": [text("out")] },
            { "role": "toolResult", "toolCallId": "d", "isError": false, "details": { "patch": "+a" } },
            { "role": "assistant", "content": [text("Done.")] },
        ]);
        let payload = payload("spawn", &details);
        let details = payload.details().unwrap();
        assert_eq!(details["results"][0]["messages"], kept);
        assert_eq!((details.get("agentScope"), subagent_cost(details)), (None, 0.5));
    }

    #[test]
    fn images_are_kept_as_the_file() {
        let payload = payload("read", &Value::Null);
        let image = payload.content.images().next().unwrap();
        assert_eq!((&*image.mime_type, &*image.bytes), ("image/png", &[1, 2, 3][..]));
        let broken = json!({ "type": "image", "mimeType": "image/png", "data": "not base64" });
        assert!(
            matches!(serde_json::from_value(broken).unwrap(), Block::Image(image) if image.bytes.is_empty())
        );
    }
}
