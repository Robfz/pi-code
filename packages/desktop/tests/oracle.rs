//! Replays the TypeScript reducers' steps (`oracle/generate.ts`) and compares every state.

use std::process::Command;

use pi_code_client::live::LiveState;
use pi_code_client::protocol::{ServerEvent, Snapshot};
use pi_code_client::session::Session;
use pi_code_client::turns::{
    ActivityKind, CallStatus, Item, Step as TurnStep, StepKind, Turn, Turns, fold_steps, group_count_label,
    group_steps, live_steps,
};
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

fn keys(steps: &[&TurnStep]) -> Vec<Value> {
    steps.iter().map(|step| json!(&*step.key)).collect()
}

fn stats(turn: &Turn) -> Value {
    let stats = turn.stats("/");
    let mut json = json!({ "cost": (stats.cost * 1e9).round() / 1e9 });
    if let Some(duration) = stats.duration_ms {
        json["durationMs"] = json!(duration);
    }
    if let Some(text) = &stats.final_text {
        json["finalText"] = json!(&**text);
    }
    if !stats.files.is_empty() {
        let list = stats.files.iter().map(|file| {
            json!({ "path": file.path, "additions": file.counts.additions, "deletions": file.counts.deletions,
                "written": file.written })
        });
        json["files"] = json!({ "additions": stats.counts().additions, "deletions": stats.counts().deletions,
            "list": list.collect::<Vec<_>>() });
    }
    json
}

/// The turns as `oracle/generate.ts` prints the web client's.
fn transcript(turns: &Turns, session: &Session) -> Value {
    let live = &session.live;
    // Without the calls running on their own, which the web client adds in a hook.
    let in_flight = LiveState { streaming: live.streaming.clone(), ..Default::default() };
    let streaming = live_steps(&in_flight, &Turns::default());
    let step = |step: &TurnStep| {
        let kind = match step.kind {
            StepKind::Text { .. } => "text",
            StepKind::Thinking(_) => "thinking",
            StepKind::Tool(_) => "tool",
            StepKind::Stop(_) => "stop",
            StepKind::Entry(_) => "entry",
        };
        let status = (kind == "tool").then(|| match turns.step_status(live, step) {
            CallStatus::Streaming => "streaming",
            CallStatus::Running => "running",
            CallStatus::Done => "done",
            CallStatus::Failed => "error",
        });
        json!({ "kind": kind, "key": &*step.key, "status": status })
    };
    let failed = |call: &str| turns.result(call).is_some_and(|result| result.is_error);
    let item = |item: Item| match item {
        Item::Step(step) => json!(&*step.key),
        Item::Group(steps) => {
            json!({ "label": group_count_label(steps.iter().copied()), "keys": keys(&steps) })
        }
    };
    let turn = |turn: &Turn| {
        json!({
            "id": &*turn.id,
            "user": turn.user().is_some(),
            "steps": turn.steps.iter().map(step).collect::<Vec<_>>(),
            "items": group_steps(&turn.steps, failed).into_iter().map(item).collect::<Vec<_>>(),
            "folded": keys(&fold_steps(&turn.steps).0),
            "stats": stats(turn),
        })
    };
    let activity = turns.activity(live).map(|activity| {
        let (kind, call) = match activity.kind {
            ActivityKind::Compacting => ("compacting", None),
            ActivityKind::Retrying(_) => ("retrying", None),
            ActivityKind::Thinking => ("thinking", None),
            ActivityKind::Tool(step) => (
                "tool",
                Some(if step.key.starts_with("pending-") { "pending" } else { &*step.key }.to_owned()),
            ),
            ActivityKind::Working => ("working", None),
        };
        json!({ "kind": kind, "call": call, "shownByRow": activity.shown_by_row })
    });
    json!({
        "turns": turns.iter().map(turn).collect::<Vec<_>>(),
        "streaming": streaming.iter().map(step).collect::<Vec<_>>(),
        "activity": activity,
    })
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
        let mut turns = Turns::default();
        for (index, step) in case.steps.into_iter().enumerate() {
            let label = format!("{} #{index} {}", case.name, step.event);
            let event: ServerEvent =
                serde_json::from_value(step.event).unwrap_or_else(|e| panic!("{label:.300}: {e}"));
            session.apply(index as u64 + 1, event);
            turns.sync(&session);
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
                "transcript": transcript(&turns, &session),
            });
            let (actual, expected) = (normalize(actual), normalize(step.after));
            for (key, value) in expected["transcript"].as_object().unwrap() {
                assert_eq!(&actual["transcript"][key], value, "transcript.{key} after {label:.300}");
            }
            for (key, value) in expected["live"].as_object().unwrap() {
                assert_eq!(&actual["live"][key], value, "live.{key} after {label:.300}");
            }
            assert_eq!(actual, expected, "after {label:.300}");
        }
    }
}
