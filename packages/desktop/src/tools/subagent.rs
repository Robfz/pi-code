//! `spawn`: subagents, or an ultraspawn script that runs them.

use gpui_kit::assets::IconName;
use serde_json::Value;

use super::{Target, Tone, ToolCall, ToolLabel, ToolRenderer, plural};

pub struct Spawn;

impl ToolRenderer for Spawn {
    fn label(&self, call: &ToolCall) -> ToolLabel {
        let count = agent_count(call);
        let mut label = ToolLabel::new(IconName::Bot, call.verb("Running", "Ran", "Agents failed"))
            .target((count > 0).then(|| Target::Text(plural(count, "agent", "agents"))));
        if is_ultraspawn(call) {
            label.tone = Tone::Ultraspawn;
        }
        label
    }
}

/// The agents that ran or run, else those the call asks for.
fn agent_count(call: &ToolCall) -> usize {
    let count = |of: &Value, key: &str| of.get(key).and_then(Value::as_array).map_or(0, Vec::len);
    let started = call.details().map_or(0, |details| count(details, "results").max(count(details, "agents")));
    let asked = count(&call.args, "chain").max(count(&call.args, "tasks"));
    [started, asked, usize::from(call.arg("agent").is_some())].into_iter().find(|n| *n > 0).unwrap_or(0)
}

/// Whether the call runs a script. Its raw arguments say so before they are complete.
fn is_ultraspawn(call: &ToolCall) -> bool {
    const KEYS: [&str; 2] = ["script", "ultraspawn"];
    match &call.args_text {
        Some(text) => KEYS.iter().any(|key| text.contains(&format!("\"{key}\":"))),
        None => KEYS.iter().any(|key| call.args.get(key).is_some()),
    }
}

#[cfg(test)]
mod tests {
    use pi_code_client::turns::CallStatus::{Done, Running, Streaming};
    use serde_json::json;

    use super::super::testing::{call, line, with_result};
    use super::*;

    #[test]
    fn the_line_counts_the_agents() {
        let one = json!({ "agent": "scout", "task": "x" });
        assert_eq!(line(&call("spawn", one, Running)), "Running 1 agent");
        let two = call("spawn", json!({ "tasks": [{}, {}] }), Done);
        assert_eq!(line(&two), "Ran 2 agents");
        assert_eq!(line(&with_result(two, "", json!({ "results": [{}, {}, {}] }))), "Ran 3 agents");
    }

    #[test]
    fn a_script_has_its_own_tone() {
        let tone = |args: Value, args_text: Option<&str>| {
            let call = ToolCall { args_text: args_text.map(Into::into), ..call("spawn", args, Streaming) };
            Spawn.label(&call).tone
        };
        assert_eq!(tone(json!({ "agent": "scout" }), None), Tone::Plain);
        assert_eq!(tone(json!({ "script": "…" }), None), Tone::Ultraspawn);
        assert_eq!(tone(Value::Null, Some("{\"script\": \"…")), Tone::Ultraspawn);
    }
}
