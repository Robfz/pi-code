//! Replays the TypeScript reducers' steps (`oracle/generate.ts`) and compares every state.

use std::process::Command;

use pi_code_client::protocol::{ServerEvent, Snapshot};
use pi_code_client::session::Session;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Case {
    name: String,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Step {
    event: Value,
    after: Value,
}

/// JSON numbers as floats: JavaScript doesn't tell `1` from `1.0`.
fn normalize(value: Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64()),
        Value::Array(items) => items.into_iter().map(normalize).collect(),
        Value::Object(map) => Value::Object(map.into_iter().map(|(k, v)| (k, normalize(v))).collect()),
        other => other,
    }
}

#[test]
fn matches_the_typescript_reducers() {
    let output = Command::new("node")
        .arg("oracle/generate.ts")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("node runs");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let cases: Vec<Case> = serde_json::from_slice(&output.stdout).unwrap();
    assert!(cases.len() > 5);
    for case in cases {
        let snapshot: Snapshot = serde_json::from_value(json!({
            "agent": { "id": "a", "status": "ready" }, "state": null,
            "transcript": { "entries": [], "leafId": null }, "live": {}, "seq": 0,
        }))
        .unwrap();
        let mut session = Session::from(snapshot);
        for (index, step) in case.steps.into_iter().enumerate() {
            let label = format!("{} #{index} {}", case.name, step.event);
            let event: ServerEvent =
                serde_json::from_value(step.event).unwrap_or_else(|e| panic!("{label:.300}: {e}"));
            session.apply(index as u64 + 1, event);
            let actual = json!({
                "live": session.live,
                "leafId": session.transcript.leaf_id,
                "entries": session.transcript.entries.len(),
                "branch": session.active_branch().iter().map(|e| &e.id).collect::<Vec<_>>(),
                "sessionName": session.agent.session_name,
                "isStreaming": session.agent.is_streaming,
                "stats": session.stats,
                "gitStatus": session.git_status,
                "subagentSpend": session.subagent_spend(),
                "thinkingLevel": session.state.as_ref().and_then(|s| s.thinking_level.as_ref()),
            });
            let (actual, expected) = (normalize(actual), normalize(step.after));
            for (key, value) in expected["live"].as_object().unwrap() {
                assert_eq!(&actual["live"][key], value, "live.{key} after {label:.300}");
            }
            assert_eq!(actual, expected, "after {label:.300}");
        }
    }
}
