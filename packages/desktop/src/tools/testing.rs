//! Calls made up for the tests of the renderers.

use std::sync::Arc;

use pi_code_client::tool_result::ToolPayload;
use pi_code_client::turns::CallStatus;
use serde_json::{Value, json};

use super::{Target, ToolCall, ToolLabel, renderer};

pub fn call(name: &str, args: Value, status: CallStatus) -> ToolCall {
    ToolCall {
        name: name.into(),
        args: args.into(),
        args_text: None,
        status,
        result: None,
        partial: None,
        duration_ms: None,
        started_at: None,
        curator_url: None,
        cwd: "/repo".into(),
    }
}

pub fn with_result(call: ToolCall, text: &str, details: Value) -> ToolCall {
    let result = json!({ "content": [{ "type": "text", "text": text }], "details": details });
    ToolCall { result: Some(Arc::new(ToolPayload::from_live(&call.name, &result))), ..call }
}

/// The line's verb, target and meta.
pub fn line(call: &ToolCall) -> String {
    let ToolLabel { verb, target, meta, .. } = renderer(&call.name).label(call);
    let target = target.map(|target| match target {
        Target::Path(text) | Target::Text(text) | Target::Code { text, dir: None } => text,
        Target::Code { text, dir: Some(dir) } => format!("({dir}) {text}"),
    });
    let words = [Some(verb.to_string()), target, meta.map(|meta| meta.to_string())];
    words.into_iter().flatten().collect::<Vec<_>>().join(" ")
}
