//! Recordings for fake pi written by a test, for the harness to run by path.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::{Value, json};

/// A recording, removed at the end of the test.
pub struct Recording(PathBuf);

impl Recording {
    /// A session of messages, given with their role or, for what else an answer can be, `thinking` or
    /// `error`, with nothing to run.
    pub fn session(messages: &[(&str, String)]) -> Self {
        let entries = messages.iter().enumerate().map(|(ix, (role, text))| entry(ix, role, text));
        Self::write(&[], entries.collect())
    }

    /// A session of messages as pi writes them, with nothing to run.
    pub fn messages(messages: &[Value]) -> Self {
        Self::write(&[], messages.iter().enumerate().map(|(ix, message)| wrap(ix, message.clone())).collect())
    }

    /// An empty session with a name.
    pub fn named(name: &str) -> Self {
        let recording = Self::write(&[], Vec::new());
        let text = fs::read_to_string(&recording.0).unwrap();
        let named = format!("\"data\":{{\"sessionName\":{},\"model\"", json!(name));
        assert!(text.contains(r#""data":{"model""#));
        fs::write(&recording.0, text.replacen(r#""data":{"model""#, &named, 1)).unwrap();
        recording
    }

    /// The recording at `path`, from this package, with another text in the place of `text`.
    pub fn with(path: &str, text: &str, other: &str) -> Self {
        let recording = Self::write(&[], Vec::new());
        let from = |text: &str| json!(text).to_string().trim_matches('"').to_owned();
        let lines = fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap();
        assert!(lines.contains(&from(text)));
        fs::write(&recording.0, lines.replace(&from(text), &from(other))).unwrap();
        recording
    }

    /// An empty session that takes `name`.
    pub fn renamed(name: &str) -> Self {
        let lines = [
            ("in", json!({ "id": "c1", "type": "set_session_name", "name": name })),
            (
                "out",
                json!({ "id": "c1", "type": "response", "command": "set_session_name", "success": true }),
            ),
        ];
        Self::write(&lines, Vec::new())
    }

    /// A run that ends with `answer`, which is also what pi says its last answer was.
    pub fn run(answer: &str) -> Self {
        let message = |ix, role, text| entry(ix, role, text)["message"].clone();
        let (user, assistant) = (message(0, "user", "Go"), message(1, "assistant", answer));
        let lines = [
            ("in", json!({ "id": "c1", "type": "prompt", "message": "Go" })),
            ("out", json!({ "id": "c1", "type": "response", "command": "prompt", "success": true })),
            ("out", json!({ "type": "agent_start" })),
            ("out", json!({ "type": "message_start", "message": user })),
            ("out", json!({ "type": "message_end", "message": user })),
            ("out", json!({ "type": "message_start", "message": assistant })),
            ("out", json!({ "type": "message_end", "message": assistant })),
            ("in", json!({ "id": "q8", "type": "get_entries" })),
            (
                "out",
                json!({ "id": "q8", "type": "response", "command": "get_entries", "success": true,
                    "data": { "entries": [entry(0, "user", "Go"), entry(1, "assistant", answer)], "leafId": "m1" } }),
            ),
            ("out", json!({ "type": "agent_end", "messages": [] })),
            ("out", json!({ "type": "agent_settled" })),
            ("in", json!({ "id": "q9", "type": "get_last_assistant_text" })),
            (
                "out",
                json!({ "id": "q9", "type": "response", "command": "get_last_assistant_text", "success": true,
                    "data": { "text": answer } }),
            ),
        ];
        Self::write(&lines, Vec::new())
    }

    /// A run whose call has returned `output` so far, and doesn't end.
    pub fn running(tool: &str, args: Value, output: &str) -> Self {
        let user = entry(0, "user", "Go")["message"].clone();
        let mut asked = entry(1, "assistant", "")["message"].clone();
        asked["content"] = json!([{ "type": "toolCall", "id": "r", "name": tool, "arguments": args }]);
        let event = |kind: &str, more: Value| {
            let mut event = json!({ "type": kind, "toolCallId": "r", "toolName": tool, "args": args });
            event.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            ("out", event)
        };
        let partial = json!({ "content": [{ "type": "text", "text": output }] });
        let lines = [
            ("in", json!({ "id": "c1", "type": "prompt", "message": "Go" })),
            ("out", json!({ "id": "c1", "type": "response", "command": "prompt", "success": true })),
            ("out", json!({ "type": "agent_start" })),
            ("out", json!({ "type": "message_start", "message": user })),
            ("out", json!({ "type": "message_end", "message": user })),
            ("out", json!({ "type": "message_start", "message": asked })),
            ("out", json!({ "type": "message_end", "message": asked })),
            event("tool_execution_start", json!({})),
            event("tool_execution_update", json!({ "partialResult": partial })),
        ];
        Self::write(&lines, Vec::new())
    }

    pub fn path(&self) -> &str {
        self.0.to_str().unwrap()
    }

    /// What pi says at the start is `dev/composer.jsonl`'s, but for the entries.
    fn write(lines: &[(&str, Value)], entries: Vec<Value>) -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let start = include_str!("../../../dev/composer.jsonl").lines().take(8);
        let mut start: Vec<Value> = start.map(|line| serde_json::from_str(line).unwrap()).collect();
        let leaf = entries.last().map_or(Value::Null, |entry| entry["id"].clone());
        start[3]["line"]["data"] = json!({ "entries": entries, "leafId": leaf });
        let lines = lines
            .iter()
            .enumerate()
            .map(|(ix, (dir, line))| json!({ "t": 100 + ix, "dir": dir, "line": line }));
        let text: String = start.into_iter().chain(lines).map(|line| format!("{line}\n")).collect();
        let name =
            format!("recording-{}-{}.jsonl", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        let folder = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/target/recordings"));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join(name);
        fs::write(&path, text).unwrap();
        Self(path)
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn entry(ix: usize, role: &str, text: &str) -> Value {
    let mut message = match role {
        "thinking" => {
            json!({ "role": "assistant", "content": [{ "type": "thinking", "thinking": text }], "stopReason": "stop" })
        }
        "error" => json!({ "role": "assistant", "content": [], "stopReason": "error", "errorMessage": text }),
        "custom" => json!({ "role": role, "customType": "note", "content": text, "display": true }),
        _ => json!({ "role": role, "content": [{ "type": "text", "text": text }], "stopReason": "stop" }),
    };
    message["timestamp"] = json!(1_790_000_000_000_u64 + ix as u64);
    wrap(ix, message)
}

/// The entry of the message at `ix`, after the one before.
fn wrap(ix: usize, message: Value) -> Value {
    json!({
        "type": "message", "id": format!("m{ix}"), "parentId": ix.checked_sub(1).map(|ix| format!("m{ix}")),
        "timestamp": "2026-09-21T14:13:21.000Z", "message": message,
    })
}
