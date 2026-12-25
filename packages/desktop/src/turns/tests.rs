//! The cases of the web client's `turns.test`, `grouping.test`, `live-steps.test` and
//! `live-status.test`. `tests/oracle.rs` compares both on the recorded fixtures.

use serde_json::{Value, json};

use super::*;
use crate::live::LiveState;
use crate::protocol::{ServerEvent, Snapshot};

fn session(entries: &[Value], live: Value) -> Session {
    let leaf = entries.last().map_or(Value::Null, |entry| entry["id"].clone());
    let snapshot = json!({
        "agent": { "id": "a", "status": "ready" }, "state": null, "live": live, "seq": 0,
        "transcript": { "entries": entries, "leafId": leaf },
    });
    Session::from(serde_json::from_value::<Snapshot>(snapshot).unwrap())
}

/// Entries of messages, each after the one before.
fn chain(messages: &[Value]) -> Vec<Value> {
    let entry = |(ix, message): (usize, &Value)| {
        let parent = ix.checked_sub(1).map(|ix| format!("e{ix}"));
        json!({ "type": "message", "id": format!("e{ix}"), "parentId": parent, "message": message })
    };
    messages.iter().enumerate().map(entry).collect()
}

fn turns(entries: &[Value]) -> Turns {
    let mut turns = Turns::default();
    turns.sync(&session(entries, json!({})));
    turns
}

fn live(state: Value) -> LiveState {
    serde_json::from_value(state).unwrap()
}

fn append(session: &mut Session, entries: Vec<Value>) {
    let leaf = entries.last().unwrap()["id"].clone();
    let event = json!({ "type": "entries_appended", "entries": entries, "leafId": leaf });
    session.apply(session.seq + 1, serde_json::from_value::<ServerEvent>(event).unwrap());
}

fn user(timestamp: u32) -> Value {
    json!({ "role": "user", "content": "go", "timestamp": timestamp })
}

fn assistant(content: Value) -> Value {
    let usage = json!({ "cost": { "total": 0.01 } });
    json!({ "role": "assistant", "content": content, "stopReason": "stop", "usage": usage, "timestamp": 0 })
}

fn with(mut message: Value, fields: Value) -> Value {
    message.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
    message
}

fn text(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

fn call(id: &str, name: &str, args: Value) -> Value {
    json!({ "type": "toolCall", "id": id, "name": name, "arguments": args })
}

fn result(id: &str, name: &str, fields: Value) -> Value {
    let message = json!({ "role": "toolResult", "toolCallId": id, "toolName": name, "timestamp": 0 });
    with(message, fields)
}

fn kinds(steps: &[Step]) -> Vec<&'static str> {
    let kind = |step: &Step| match step.kind {
        StepKind::Text { .. } => "text",
        StepKind::Thinking(_) => "thinking",
        StepKind::Tool(_) => "tool",
        StepKind::Stop(_) => "stop",
        StepKind::Entry(_) => "entry",
    };
    steps.iter().map(kind).collect()
}

fn keys<'a>(steps: impl IntoIterator<Item = &'a Step>) -> Vec<&'a str> {
    steps.into_iter().map(|step| &*step.key).collect()
}

// ---------------------------------------------------------------------------
// Turns

#[test]
fn entries_before_the_first_message_are_a_turn_without_the_starting_settings() {
    let change = |id: &str, parent: Value| json!({ "type": "model_change", "provider": "p", "modelId": "m", "id": id, "parentId": parent });
    let message = json!({ "type": "message", "id": "u1", "parentId": "m0", "message": user(0) });
    let turns = turns(&[change("m0", Value::Null), message, change("m1", json!("u1"))]);
    assert_eq!(turns.iter().map(|turn| &*turn.id).collect::<Vec<_>>(), ["start", "u1"]);
    assert!(turns[0].user().is_none() && turns[0].steps.is_empty());
    assert_eq!(keys(&turns[1].steps), ["m1"]);
}

#[test]
fn stops_are_steps() {
    let stopped = |fields: Value| {
        let turns = turns(&chain(&[user(0), with(assistant(json!([text("so")])), fields)]));
        assert_eq!(kinds(&turns[0].steps), ["text", "stop"]);
        let Step { kind: StepKind::Stop(stop), key } = &turns[0].steps[1] else { unreachable!() };
        assert_eq!(&**key, "e1:stop");
        stop.clone()
    };
    let aborted = json!({ "stopReason": "error", "errorMessage": "This operation was aborted" });
    assert_eq!(stopped(aborted), Stop::Aborted);
    assert_eq!(stopped(json!({ "stopReason": "length" })), Stop::Truncated);
    assert_eq!(stopped(json!({ "stopReason": "error", "errorMessage": "no" })), Stop::Error("no".into()));
    let unsaid = Stop::Error("The model returned an error".into());
    assert_eq!(stopped(json!({ "stopReason": "error" })), unsaid);
}

#[test]
fn hidden_entries_have_no_step() {
    let custom =
        |display: bool| json!({ "role": "custom", "customType": "note", "content": "x", "display": display });
    let turns = turns(&chain(&[user(0), custom(false), custom(true), json!({ "role": "system" })]));
    assert_eq!(keys(&turns[0].steps), ["e2"]);
}

#[test]
fn an_entry_changes_the_turn_it_lands_in() {
    let calls = json!([call("c1", "read", json!({}))]);
    let messages = [user(0), assistant(calls), user(0), assistant(json!([text("second")]))];
    let entries = chain(&messages);
    let mut session = session(&entries[..3], json!({}));
    let mut turns = Turns::default();
    assert_eq!(turns.sync(&session), Changed { from: 0, rebuilt: false });
    assert_eq!(turns.sync(&session), Changed { from: 2, rebuilt: false }, "nothing new");

    append(&mut session, vec![entries[3].clone()]);
    assert_eq!(turns.sync(&session), Changed { from: 1, rebuilt: false });
    assert_eq!(kinds(&turns[1].steps), ["text"]);

    // A late result changes the turn of its call.
    let late = json!({ "type": "message", "id": "e4", "parentId": "e3", "message": result("c1", "read", json!({})) });
    append(&mut session, vec![late]);
    assert_eq!(turns.sync(&session), Changed { from: 0, rebuilt: false });
    assert!(turns.result("c1").is_some());

    let event = json!({ "type": "entries_appended", "entries": [], "leafId": "e1" });
    session.apply(session.seq + 1, serde_json::from_value(event).unwrap());
    assert_eq!(turns.sync(&session), Changed { from: 0, rebuilt: true });
    assert_eq!(turns.len(), 1);
    assert!(turns.result("c1").is_some(), "results of every branch");
}

// ---------------------------------------------------------------------------
// Stats

fn stats(messages: &[Value], cwd: &str) -> std::rc::Rc<TurnStats> {
    turns(&chain(messages))[0].stats(cwd)
}

#[test]
fn the_final_text_comes_after_the_last_tool_or_thinking() {
    let read = call("c1", "read", json!({ "path": "a" }));
    let mut messages = vec![user(0), assistant(json!([text("Let me look."), read]))];
    assert_eq!(stats(&messages, "").final_text, None);
    messages.push(result("c1", "read", json!({})));
    messages.push(assistant(json!([text("First part."), text("Second part.")])));
    assert_eq!(stats(&messages, "").final_text.as_deref(), Some("First part.\n\nSecond part."));
}

#[test]
fn a_turn_takes_from_the_message_to_the_end_of_the_last_answer() {
    let read = assistant(json!([call("c1", "read", json!({}))]));
    let messages = |last: Value| {
        let read = with(read.clone(), json!({ "timestamp": 2000, "durationMs": 300 }));
        [user(1000), read, with(assistant(json!([text("done")])), last)]
    };
    let duration = |last: Value| stats(&messages(last), "").duration_ms;
    assert_eq!(duration(json!({ "timestamp": 5000, "durationMs": 1500 })), Some(5500.));
    assert_eq!(duration(json!({ "timestamp": 5000 })), Some(4000.));
    assert_eq!(stats(&[assistant(json!([text("hi")]))], "").duration_ms, None);
}

#[test]
fn the_cost_includes_the_subagents() {
    let details = json!({ "results": [{ "usage": { "cost": 0.2 } }, { "usage": { "cost": 0.3 } }] });
    let messages = [
        user(0),
        assistant(json!([call("s1", "spawn", json!({}))])),
        result("s1", "spawn", json!({ "details": details })),
        assistant(json!([text("done")])),
    ];
    assert!((stats(&messages, "").cost - 0.52).abs() < 1e-9);
}

#[test]
fn changed_files_are_those_of_successful_edits_and_writes() {
    let patch = json!({ "details": { "patch": "@@ -1,2 +1,2 @@\n-a\n+b\n c\n" } });
    let calls = json!([
        call("w1", "write", json!({ "path": "new.txt", "content": "1\n2\n3\n" })),
        call("e1", "edit", json!({ "path": "new.txt" })),
        call("e2", "edit", json!({ "file_path": "/repo/src/other.txt" })),
        call("e3", "edit", json!({ "path": "failed.txt" })),
        call("e4", "edit", json!({ "path": "src/other.txt" })),
        call("r1", "read", json!({ "path": "read.txt" })),
        call("w2", "write", json!({ "path": "/elsewhere/b.ts", "content": "1" })),
    ]);
    let messages = [
        user(0),
        assistant(calls),
        result("w1", "write", json!({})),
        result("e1", "edit", patch.clone()),
        result("e2", "edit", patch.clone()),
        result("e3", "edit", json!({ "isError": true })),
        result("e4", "edit", patch),
        result("r1", "read", json!({})),
        result("w2", "write", json!({})),
    ];
    let stats = stats(&messages, "/repo");
    let files: Vec<_> = stats
        .files
        .iter()
        .map(|file| (file.path.as_str(), file.counts.additions, file.counts.deletions, file.written))
        .collect();
    // In the order first changed. Written then edited counts as edited.
    assert_eq!(
        files,
        [("new.txt", 4, 1, false), ("src/other.txt", 2, 2, false), ("/elsewhere/b.ts", 1, 0, true)]
    );
    assert_eq!(stats.counts(), FileCounts { additions: 7, deletions: 3 });
}

// ---------------------------------------------------------------------------
// Grouping

fn tool(id: &str, name: &str) -> Step {
    Step { key: id.into(), kind: StepKind::Tool(ToolStep { name: name.into(), ..Default::default() }) }
}

fn thinking(key: &str) -> Step {
    Step { key: key.into(), kind: StepKind::Thinking(Thinking { text: "hmm".into(), ..Default::default() }) }
}

fn text_step(key: &str) -> Step {
    Step { key: key.into(), kind: StepKind::Text { text: "some text".into(), streaming: false } }
}

fn stop(key: &str) -> Step {
    Step { key: key.into(), kind: StepKind::Stop(Stop::Aborted) }
}

fn entry(key: &str) -> Step {
    let entry = json!({ "id": key, "type": "model_change", "provider": "p", "modelId": "m" });
    Step { key: key.into(), kind: StepKind::Entry(serde_json::from_value(entry).unwrap()) }
}

/// The keys of the items, a group's in brackets.
fn shape(steps: &[Step], failed: &str) -> String {
    let items = group_steps(steps, |id| id == failed);
    let items = items.into_iter().map(|item| match item {
        Item::Step(step) => step.key.to_string(),
        Item::Group(steps) => format!("[{}]", keys(steps).join(" ")),
    });
    items.collect::<Vec<_>>().join(" ")
}

#[test]
fn consecutive_exploration_calls_are_grouped() {
    let names =
        ["read", "grep", "find", "ls", "web_search", "fetch_content", "source_check", "get_search_content"];
    let steps: Vec<Step> = names.iter().map(|name| tool(name, name)).collect();
    assert_eq!(shape(&steps, ""), format!("[{}]", names.join(" ")));
}

#[test]
fn a_group_has_the_thinking_between_its_calls() {
    let [r1, r2] = ["r1", "r2"].map(|id| tool(id, "read"));
    let [k0, k1, k2, k3] = ["k0", "k1", "k2", "k3"].map(thinking);
    assert_eq!(shape(&[k0, r1.clone(), k1.clone(), k2, r2, k3], ""), "k0 [r1 k1 k2 r2] k3");
    assert_eq!(shape(&[r1, k1, text_step("x")], ""), "r1 k1 x", "a lone call");
}

#[test]
fn anything_else_ends_a_group() {
    let others = ["edit", "write", "bash", "spawn", "mcp", "mystery"].map(|name| tool("x", name));
    for step in others.into_iter().chain([text_step("x"), entry("x"), stop("x")]) {
        let [r1, r2, r3, r4] = ["r1", "r2", "r3", "r4"].map(|id| tool(id, "read"));
        let steps = [r1, r2, thinking("k1"), step, r3, r4];
        assert_eq!(shape(&steps, ""), "[r1 r2] k1 x [r3 r4]");
    }
    let reads = ["r1", "r2", "r3", "r4"].map(|id| tool(id, "read"));
    assert_eq!(shape(&reads, "r3"), "[r1 r2] r3 r4", "a failed call");
}

#[test]
fn the_label_counts_the_calls_by_kind() {
    let label = |names: &[&str]| {
        let steps: Vec<Step> = names.iter().map(|name| tool("x", name)).chain([thinking("k")]).collect();
        group_count_label(&steps)
    };
    let names = ["web_search", "read", "grep", "read", "find", "read", "source_check", "fetch_content"];
    assert_eq!(label(&names), "3 files, 2 searches, 2 web searches, 1 page");
    assert_eq!(label(&["read", "ls", "ls"]), "1 file, 2 listings");
}

#[test]
fn the_work_folds_and_the_final_text_stays() {
    let steps = [
        entry("e0"),
        thinking("k1"),
        text_step("t1"),
        tool("r1", "read"),
        text_step("t2"),
        text_step("t3"),
        stop("s1"),
    ];
    let (work, rest) = fold_steps(&steps);
    assert_eq!((keys(work), keys(rest)), (vec!["k1", "t1", "r1"], vec!["e0", "t2", "t3", "s1"]));
    assert!(fold_steps(&[text_step("t1"), text_step("t2")]).0.is_empty());
}

// ---------------------------------------------------------------------------
// Live

#[test]
fn streaming_blocks_are_steps() {
    let state = live(json!({ "streaming": { "timestamp": 1, "blocks": {
        "0": { "type": "text", "text": " \n\t ", "done": false },
        "1": { "type": "thinking", "text": "  ", "done": true, "startedAt": 10, "endedAt": 20 },
        "2": { "type": "thinking", "text": "", "done": false, "startedAt": 30 },
        "3": { "type": "thinking", "text": "hmm", "done": true, "startedAt": 40, "endedAt": 50 },
        "4": { "type": "text", "text": " answer ", "done": false },
        "10": { "type": "toolCall", "id": "", "name": "", "argsText": "{\"pa" },
        "11": { "type": "toolCall", "id": "t1", "name": "read", "argsText": "{}",
            "call": { "id": "t1", "name": "read", "arguments": { "path": "a.ts" } } },
    } } }));
    let steps = live_steps(&state, &Turns::default());
    assert_eq!(keys(&steps), ["1:2", "1:3", "1:4", "pending-10", "t1"]);
    let thinking = |ix: usize| match &steps[ix].kind {
        StepKind::Thinking(thinking) => thinking.clone(),
        _ => panic!("not thinking"),
    };
    assert_eq!(thinking(0), Thinking { live: true, ..Default::default() });
    let done = Thinking { text: "hmm".into(), duration_ms: Some(10.), ..Default::default() };
    assert_eq!(thinking(1), done);
    assert!(matches!(&steps[2].kind, StepKind::Text { text, streaming: true } if &**text == " answer "));
    let call = |ix: usize| match &steps[ix].kind {
        StepKind::Tool(call) => call.clone(),
        _ => panic!("not a call"),
    };
    let unnamed = ToolStep { args_text: Some("{\"pa".into()), ..Default::default() };
    assert_eq!(call(3), unnamed);
    let args = Arc::new(json!({ "path": "a.ts" }));
    assert_eq!(call(4), ToolStep { name: "read".into(), args, args_text: None });

    let untimed =
        json!({ "streaming": { "blocks": { "0": { "type": "text", "text": "hi", "done": false } } } });
    assert_eq!(keys(&live_steps(&live(untimed), &Turns::default())), ["live:0"]);
}

#[test]
fn running_tools_without_a_call_come_last() {
    let calls = json!([call("c1", "read", json!({}))]);
    let turns = turns(&chain(&[user(0), assistant(calls)]));
    let run =
        |name: &str, status: &str| json!({ "toolName": name, "args": { "pattern": "x" }, "status": status });
    let state = live(json!({
        "run": { "active": true },
        "streaming": { "timestamp": 5, "blocks": {
            "0": { "type": "text", "text": "checking", "done": true },
            "1": { "type": "toolCall", "id": "s1", "name": "bash", "argsText": "" },
        } },
        "tools": { "c1": run("read", "running"), "s1": run("bash", "running"), "o1": run("grep", "error") },
    }));
    let steps = live_steps(&state, &turns);
    assert_eq!(keys(&steps), ["5:0", "s1", "o1"]);
    assert!(
        matches!(&steps[2].kind, StepKind::Tool(call) if &*call.name == "grep" && call.args["pattern"] == "x")
    );
}

#[test]
fn a_block_committed_while_it_is_in_flight_shows_once() {
    let turns = turns(&chain(&[user(0), assistant(json!([text("Reading first.")]))]));
    let blocks = json!({ "0": { "type": "text", "text": "Reading first.", "done": true } });
    let state = live(json!({ "streaming": { "timestamp": 0, "blocks": blocks } }));
    assert!(live_steps(&state, &turns).is_empty());
}

#[test]
fn a_call_runs_as_its_result_its_run_or_its_turn_say() {
    let calls = |id: &str| assistant(json!([call(id, "read", json!({}))]));
    let messages = [user(0), calls("old"), user(0), calls("done"), calls("failed"), calls("open")];
    let results = [result("done", "read", json!({})), result("failed", "read", json!({ "isError": true }))];
    let turns = turns(&chain(&[&messages[..], &results].concat()));
    let status = |state: Value, call: &str, streaming| turns.status(&live(state), call, streaming);
    let active = json!({ "run": { "active": true } });
    assert_eq!(status(active.clone(), "done", false), CallStatus::Done);
    assert_eq!(status(active.clone(), "failed", false), CallStatus::Failed);
    assert_eq!(status(active.clone(), "open", false), CallStatus::Running);
    assert_eq!(status(active.clone(), "new", true), CallStatus::Streaming);
    assert_eq!(status(active.clone(), "new", false), CallStatus::Running);
    assert_eq!(status(active, "old", false), CallStatus::Done, "left unanswered");
    assert_eq!(status(json!({}), "open", false), CallStatus::Done);
    let pending = json!({ "run": { "active": true }, "pendingUser": user(0) });
    assert_eq!(status(pending.clone(), "open", false), CallStatus::Done, "in the turn before");
    assert_eq!(status(pending, "new", false), CallStatus::Running);
    let run = |status: &str| json!({ "tools": { "open": { "toolName": "read", "status": status } } });
    assert_eq!(status(run("running"), "open", false), CallStatus::Running);
    assert_eq!(status(run("error"), "open", false), CallStatus::Failed);
}

#[test]
fn the_activity_is_the_most_telling_one() {
    let activity = |state: Value, turns: &Turns| {
        let state = live(state);
        let activity = turns.activity(&state)?;
        let kind = match activity.kind {
            ActivityKind::Compacting => "compacting".into(),
            ActivityKind::Retrying(retry) => format!("retrying {}", retry.attempt),
            ActivityKind::Thinking => "thinking".into(),
            ActivityKind::Tool(step) => format!("tool {}", step.key),
            ActivityKind::Working => "working".into(),
        };
        Some((kind, activity.shown_by_row))
    };
    let none = Turns::default();
    let is = |kind: &str, shown| Some((kind.to_owned(), shown));
    let retry = json!({ "attempt": 2, "maxAttempts": 3, "delayMs": 0, "errorMessage": "x", "startedAt": 0 });
    let read = |status: &str| json!({ "t1": { "toolName": "read", "status": status } });
    let block = |block: Value| json!({ "blocks": { "0": block } });
    let thinking = block(json!({ "type": "thinking", "text": "Hm", "done": false }));

    assert_eq!(activity(json!({}), &none), None);
    assert_eq!(activity(json!({ "run": { "active": true } }), &none), is("working", false));
    let compacting =
        json!({ "run": { "active": false, "compaction": { "reason": "manual" }, "retry": retry } });
    assert_eq!(activity(compacting, &none), is("compacting", false));
    let retrying = json!({ "run": { "active": true, "retry": retry }, "tools": read("running") });
    assert_eq!(activity(retrying, &none), is("retrying 2", true));
    let state = json!({ "run": { "active": true }, "streaming": thinking, "tools": read("running") });
    assert_eq!(activity(state, &none), is("thinking", true));
    let state = json!({ "run": { "active": true }, "tools": read("running") });
    assert_eq!(activity(state, &none), is("tool t1", true));
    let answering = block(json!({ "type": "text", "text": "Hello", "done": false }));
    let state = json!({ "run": { "active": true }, "streaming": answering, "tools": read("done") });
    assert_eq!(activity(state, &none), is("working", false));
    let calling = block(json!({ "type": "toolCall", "id": "c2", "name": "bash", "argsText": "{\"comm" }));
    let state = json!({ "run": { "active": true }, "streaming": calling });
    assert_eq!(activity(state, &none), is("tool c2", true));
    let unanswered = turns(&chain(&[assistant(json!([call("c1", "read", json!({}))]))]));
    assert_eq!(activity(json!({ "run": { "active": true } }), &unanswered), is("tool c1", true));
}
