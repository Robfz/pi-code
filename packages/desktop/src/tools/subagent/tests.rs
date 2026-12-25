//! What the line of a call says, and what is said of an agent. How the body behaves is tested in the
//! window (`app/tests/subagents.rs`).

use std::sync::Arc;

use pi_code_client::subagents::{AgentStatus, Spawned, Subagent};
use pi_code_client::tool_result::ToolPayload;
use pi_code_client::turns::CallStatus::{Done, Failed, Running, Streaming};
use serde_json::{Value, json};

use super::super::testing::{call, line, with_result};
use super::super::{Tone, ToolCall, ToolRenderer as _};
use super::agents::{AgentEnd, status};
use super::{Spawn, TEXT_BYTES, TEXT_LINES, chunks};

fn running(args: Value, details: Value) -> ToolCall {
    let partial = json!({ "content": [], "details": details });
    let partial = Some(Arc::new(ToolPayload::from_live("spawn", &partial)));
    ToolCall { partial, ..call("spawn", args, Running) }
}

fn agent(result: Value) -> Arc<Subagent> {
    match Spawned::read(&json!({ "mode": "single", "results": [result] })) {
        Some(Spawned::Agents(run)) => run.agents[0].clone(),
        other => panic!("{other:?}"),
    }
}

/// The names of the parts of the open row.
fn parts(call: &ToolCall) -> Vec<String> {
    Spawn.parts(call, &|_| false).into_iter().map(|part| part.name).collect()
}

#[test]
fn the_line_counts_the_agents() {
    let one = json!({ "agent": "scout", "task": "x" });
    assert_eq!(line(&call("spawn", one, Running)), "Running 1 agent");
    let two = call("spawn", json!({ "tasks": [{}, {}] }), Done);
    assert_eq!(line(&two), "Ran 2 agents");
    let failed = call("spawn", json!({ "chain": [{}, {}, {}] }), Failed);
    assert_eq!(line(&failed), "Agents failed 3 agents");
    assert_eq!(line(&call("spawn", json!({}), Done)), "Ran");
}

#[test]
fn the_line_says_how_far_the_agents_are() {
    let of = |mode: &str, results: Value| json!({ "mode": mode, "results": results });
    let (done, runs, failed) =
        (json!({ "durationMs": 1 }), json!({}), json!({ "exitCode": 1, "durationMs": 1 }));
    let queued = json!({ "exitCode": -1 });
    for (mode, results, expected) in [
        ("single", json!([runs]), "Running 1 agent"),
        ("parallel", json!([done, queued, failed]), "Running 3 agents · 2/3 done, 1 running"),
        ("chain", json!([done, runs]), "Running 2 agents · step 2 running"),
    ] {
        assert_eq!(line(&running(json!({}), of(mode, results))), expected);
    }
    let over = |mode: &str| {
        line(&with_result(call("spawn", json!({}), Done), "", of(mode, json!([done, failed, queued]))))
    };
    assert_eq!(over("parallel"), "Ran 3 agents · 1/3 succeeded");
    assert_eq!(over("chain"), "Ran 3 agents · 1/3 steps");
}

#[test]
fn a_script_has_its_own_tone() {
    let tone = |args: Value, args_text: Option<&str>| {
        let call = ToolCall { args_text: args_text.map(Into::into), ..call("spawn", args, Streaming) };
        Spawn.label(&call).tone
    };
    assert_eq!(tone(json!({ "agent": "scout", "task": "echo \"script\": 1" }), None), Tone::Plain);
    assert_eq!(tone(json!({ "script": "…" }), None), Tone::Ultraspawn);
    assert_eq!(tone(json!({ "ultraspawn": "review" }), None), Tone::Ultraspawn);
    assert_eq!(tone(Value::Null, Some("{\"script\": \"…")), Tone::Ultraspawn);
    assert_eq!(tone(Value::Null, Some("{\"ultraspawn\" :")), Tone::Ultraspawn);
    assert_eq!(tone(Value::Null, Some("{\"agent\": \"sc")), Tone::Plain);
    assert_eq!(tone(Value::Null, Some(r#"{"task": "echo \"script\": 1"#)), Tone::Plain);
}

#[test]
fn an_agent_runs_until_its_process_ends() {
    let status = |result: Value, is_active| status(&agent(result), is_active);
    assert_eq!(status(json!({ "exitCode": -1 }), true), AgentStatus::Running);
    assert_eq!(status(json!({ "exitCode": -1 }), false), AgentStatus::Failed);
    assert_eq!(status(json!({}), true), AgentStatus::Running);
    assert_eq!(status(json!({}), false), AgentStatus::Done);
    assert_eq!(status(json!({ "durationMs": 1 }), true), AgentStatus::Done);
    assert_eq!(status(json!({ "durationMs": 1, "stopReason": "aborted" }), false), AgentStatus::Failed);
}

#[test]
fn what_an_agent_used_and_why_it_failed() {
    let end = |result: Value, status| AgentEnd::new(&agent(result), status);
    let usage = json!({ "turns": 1, "input": 12345, "output": 1500000, "cost": 0.5 });
    assert_eq!(end(json!({ "usage": usage }), AgentStatus::Done).usage, "1 turn ↑12k ↓1.5M $0.5000");
    let failure = |result: Value, status| end(result, status).failure.map(|failure| failure.to_string());
    let answer = json!([{ "role": "assistant", "content": [{ "type": "text", "text": "Hm" }] }]);
    let failed = AgentStatus::Failed;
    assert_eq!(failure(json!({ "errorMessage": "x", "stderr": "y" }), failed).as_deref(), Some("x"));
    assert_eq!(failure(json!({ "stderr": "y\n" }), failed).as_deref(), Some("y"));
    assert_eq!(failure(json!({ "stderr": "y", "messages": answer }), failed), None);
    assert_eq!(failure(json!({ "stderr": "a warning" }), AgentStatus::Done), None);
}

#[test]
fn the_recorded_run_goes_from_waiting_to_an_answer() {
    let recording = include_str!("../../../../../test/fixtures/subagent.jsonl");
    let lines = recording.lines().map(|line| serde_json::from_str::<Value>(line).unwrap()["line"].clone());
    let events = lines.filter(|line| line["toolName"] == "spawn");
    let agents: Vec<(AgentStatus, Arc<Subagent>)> = events
        .filter_map(|event| {
            let result = event.get("result").or(event.get("partialResult"))?;
            let agent = agent(result["details"]["results"][0].clone());
            Some((status(&agent, event["type"] != "tool_execution_end"), agent))
        })
        .collect();
    assert_eq!(agents.len(), 6);
    let calls = |ix: usize| -> Vec<(&str, bool)> {
        agents[ix].1.calls.iter().map(|call| (&*call.tool, call.result.is_some())).collect()
    };
    let end = |ix: usize| AgentEnd::new(&agents[ix].1, agents[ix].0);
    assert!(agents[0].0 == AgentStatus::Running && calls(0).is_empty() && end(0).is_waiting);
    assert_eq!(
        (calls(2), &*end(2).usage),
        (vec![("read", false)], "1 turn ↑1.9k ↓171 $0.0028 ctx:2.1k · claude-haiku-4-5")
    );
    assert!(agents[4].0 == AgentStatus::Running && end(4).output.starts_with("The contents of a.txt"));
    assert_eq!((agents[5].0, calls(5)), (AgentStatus::Done, vec![("read", true)]));
    assert_eq!(end(5).usage, "2 turns ↑4.1k ↓224 $0.0052 ctx:2.2k · claude-haiku-4-5");
}

#[test]
fn a_run_says_how_it_ended() {
    let results = json!([{ "agent": "planner", "step": 1, "durationMs": 500, "task": "x", "usage": { "turns": 1 } },
        { "agent": "worker", "step": 2, "exitCode": 1, "durationMs": 300, "errorMessage": "overloaded" }]);
    let chain = json!({ "mode": "chain", "results": results });
    let stopped = with_result(call("spawn", json!({}), Failed), "Chain stopped at step 2", chain);
    assert_eq!(line(&stopped), "Agents failed 2 agents · 1/2 steps");
    assert_eq!(stopped.error().as_deref(), Some("Chain stopped at step 2"));
    assert_eq!(
        parts(&stopped),
        ["mode", "agent-0", "agent-0:end", "agent-1", "agent-1:end", "total-0", "result-0"]
    );

    let invalid = with_result(call("spawn", json!({}), Done), "Invalid parameters.", Value::Null);
    assert_eq!(parts(&invalid), ["result-0"]);
    let asked = call("spawn", json!({ "tasks": [{ "agent": "a", "task": "b" }] }), Running);
    assert_eq!(parts(&asked), ["asked-0", "starting"]);
}

#[test]
fn a_long_text_is_cut_at_the_ends_of_lines() {
    let lines = (0..200).map(|ix| format!("Line {ix}{}", " and more".repeat(ix % 40))).collect::<Vec<_>>();
    for text in [
        lines.join("\n"),
        "x".repeat(10_000),
        "\n".repeat(100),
        format!("{}\nb", "a".repeat(9_000)),
        String::new(),
    ] {
        let pieces: Vec<&str> = chunks(&text).collect();
        assert_eq!(pieces.join("\n"), text);
        for piece in &pieces {
            let count = piece.matches('\n').count() + 1;
            assert!(
                count <= TEXT_LINES && (piece.len() <= TEXT_BYTES || count == 1),
                "{count} lines, {}",
                piece.len()
            );
        }
    }
    assert_eq!(chunks("a\nb").count(), 1);
}
