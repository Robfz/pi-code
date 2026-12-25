//! An open `spawn` call while its agents work: what it draws, and what stays where the reader left it.

use std::rc::Rc;

use gpui_kit::px;
use serde_json::{Value, json};

use super::transcript::draw;
use super::turns::{Live, answer, call, text, user};
use super::*;
use crate::views::renders::ROWS;

/// An agent that made `calls` calls, the last of which runs unless it is `done`.
fn agent(name: &str, calls: usize, done: bool) -> Value {
    let mut messages = Vec::new();
    for ix in 0..calls {
        let id = format!("{name}{ix}");
        let args = json!({ "path": format!("src/{name}{ix}.ts") });
        messages.push(json!({ "role": "assistant", "content": [call(&id, "read", args)] }));
        if done || ix + 1 < calls {
            messages.push(json!({ "role": "toolResult", "toolCallId": id, "content": [text("x")] }));
        }
    }
    if done {
        messages.push(json!({ "role": "assistant", "content": [text("All **read**.")] }));
    }
    let mut agent = json!({ "agent": name, "agentSource": "user", "task": format!("Read {name}\n\nAll of it."),
        "exitCode": 0, "messages": messages, "usage": { "turns": calls, "cost": 0.01 }, "model": "haiku" });
    if done {
        agent["durationMs"] = json!(1200);
    }
    agent
}

fn result(details: Value) -> Value {
    json!({ "content": [text("Done.")], "details": details })
}

fn parallel(agents: Vec<Value>) -> Value {
    result(json!({ "mode": "parallel", "results": agents }))
}

impl Live<'_> {
    /// The call `s` runs.
    fn spawn(&mut self, args: Value) {
        self.pi(json!({ "type": "agent_start" }));
        self.commit(answer(5000, json!([call("s", "spawn", args.clone())])));
        self.pi(
            json!({ "type": "tool_execution_start", "toolCallId": "s", "toolName": "spawn", "args": args }),
        );
    }

    fn update(&mut self, partial: Value) {
        self.pi(json!({ "type": "tool_execution_update", "toolCallId": "s", "toolName": "spawn",
            "partialResult": partial }));
    }

    fn finish(&mut self, mut result: Value) {
        for (key, value) in [("role", "toolResult"), ("toolCallId", "s"), ("toolName", "spawn")] {
            result[key] = json!(value);
        }
        self.commit(result);
    }

    fn press(&mut self, id: &'static str) {
        self.cx.update(|window, cx| window.click(id, cx));
        self.cx.run_until_parked();
        draw(self.cx);
    }

    fn shows(&mut self, label: &str) -> bool {
        shows(self.cx, label)
    }

    /// The rows of the call's body.
    fn parts(&mut self) -> Vec<String> {
        self.shown().into_iter().filter_map(|row| row.strip_prefix("s:").map(str::to_owned)).collect()
    }
}

#[gpui::test]
fn an_agents_calls_are_lines_that_follow_its_work(cx: &mut TestAppContext) {
    let mut live = Live::start(&[user("Go")], cx);
    live.spawn(json!({ "agent": "scout", "task": "Look\naround" }));
    assert!(live.shows("Running 1 agent") && live.parts().is_empty(), "closed by default");
    live.click("s");
    assert_eq!(live.parts(), ["asked-0", "starting"]);

    let single = |agent: Value| result(json!({ "mode": "single", "results": [agent] }));
    live.update(single(agent("scout", 0, false)));
    assert_eq!(live.parts(), ["agent-0", "agent-0:end"]);
    assert!(live.shows("Running scout user"));
    live.update(single(agent("scout", 2, false)));
    assert_eq!(live.parts(), ["agent-0", "agent-0:call-0", "agent-0:call-1", "agent-0:end"]);
    assert!(live.shows("Read scout0.ts") && live.shows("Reading scout1.ts"));

    let mut finished = single(agent("scout", 2, true));
    finished["details"]["results"][0]["messages"][3] = json!({ "role": "toolResult", "toolCallId": "scout1", "isError": true, "content": [text("no such file")] });
    live.finish(finished);
    assert!(live.shows("Done scout user 1.2s") && live.shows("Read failed scout1.ts no such file"));
    assert_eq!(live.parts().len(), 4);
    live.click("s");
    assert!(live.parts().is_empty() && live.shows("Ran 1 agent"));
}

#[gpui::test]
fn what_is_open_stays_open_and_in_place_while_agents_work(cx: &mut TestAppContext) {
    let names = ["ant", "bee", "cat", "dog"];
    let agents = |calls: [usize; 4], done: bool| {
        parallel(names.iter().zip(calls).map(|(name, calls)| agent(name, calls, done)).collect())
    };
    let mut live = Live::start(&[user("Go")], cx);
    live.spawn(json!({ "tasks": [{}, {}, {}, {}] }));
    live.click("s");
    live.update(agents([10, 10, 10, 10], false));
    let third = live.place_of("s:agent-2");
    // The calls of the agent before are at the top.
    live.read_from(third - 4, 10.);
    let closed = live.list().bounds_for_item(third).unwrap().size.height;
    live.press("s:agent-2:task");
    let open = live.list().bounds_for_item(third).unwrap().size.height;
    assert!(open > closed + px(40.), "the whole task: {open} after {closed}");
    let top = live.top_of("s:agent-2");
    let line = live.top_of("s:agent-1:call-9");

    // More of everything, above it and below.
    live.update(agents([20, 10, 14, 12], false));
    assert_eq!(live.place_of("s:agent-2"), third + 10);
    assert_eq!((live.top_of("s:agent-2"), live.top_of("s:agent-1:call-9")), (top, line));
    let place = live.place_of("s:agent-2");
    assert_eq!(live.list().bounds_for_item(place).unwrap().size.height, open);

    // Once the result is committed as well, at the same rows.
    live.finish(agents([25, 10, 14, 12], true));
    assert_eq!(live.top_of("s:agent-1:call-9"), line);
    let place = live.place_of("s:agent-2");
    assert_eq!(live.list().bounds_for_item(place).unwrap().size.height, open);
    assert!(live.shows("Done cat user 1.2s"));
}

#[gpui::test]
fn only_what_is_in_sight_of_many_agents_is_drawn(cx: &mut TestAppContext) {
    let agents = |calls: usize| parallel((0..16).map(|ix| agent(&format!("a{ix}-"), calls, false)).collect());
    let mut live = Live::start(&[user("Go")], cx);
    live.spawn(json!({ "tasks": [{}] }));
    live.update(agents(49));
    live.click("s");
    // How it stands, then a header, the calls and an end for each.
    assert_eq!(live.parts().len(), 1 + 16 * 51);
    let place = live.place_of("s:agent-8:call-20");
    live.read_from(place, 0.);
    ROWS.set(0);
    live.update(agents(50));
    // Four frames, of some thirty lines each and those drawn ahead.
    assert!(ROWS.get() < 4 * 60, "{} rows drawn", ROWS.get());
    assert_eq!(live.parts().len(), 1 + 16 * 52);
    assert_eq!(live.list().logical_scroll_top().item_ix, live.place_of("s:agent-8:call-20"));
}

fn script(status: &str, running: usize, more: Value) -> Value {
    let agent = |ix: usize| {
        let (status, reason) = match ix {
            _ if ix < running => ("running", None),
            _ if ix == 9 => ("failed", Some("timeout")),
            10 => ("queued", None),
            _ => ("done", None),
        };
        json!({ "id": ix, "agent": "worker", "label": format!("bed {ix}"), "phase": "fix", "phaseIndex": 1,
            "status": status, "reason": reason, "error": "no answer\nstack", "startedAt": 0, "endedAt":
            (status != "running").then_some(1200), "attempts": 2, "cost": 0.01, "isolated": ix == 0 })
    };
    let mut details = json!({
        "mode": "ultraspawn", "name": "review", "status": status, "spawned": 10,
        "phases": [{ "name": "scan", "status": "done", "startedAt": 0, "endedAt": 2500 },
            { "name": "fix", "status": "running", "startedAt": 2500 }],
        "agents": (0..11).map(agent).collect::<Vec<_>>(),
        "logs": (1..=7).map(|ix| format!("line {ix}")).collect::<Vec<_>>(),
        "results": [{ "usage": { "cost": 0.03 } }],
    });
    for (key, value) in more.as_object().into_iter().flatten() {
        details[key] = value.clone();
    }
    result(details)
}

#[gpui::test]
fn a_scripts_run_shows_the_agents_that_matter_and_opens_to_the_rest(cx: &mut TestAppContext) {
    let mut live = Live::start(&[user("Go")], cx);
    live.spawn(json!({ "ultraspawn": "review" }));
    live.update(script("running", 1, json!({})));
    assert!(live.shows("Running 11 agents · 8/11 done · 1 failed · $0.0300"));
    live.click("s");
    let agents = |live: &mut Live| -> Vec<String> {
        live.parts().into_iter().filter(|part| part.starts_with("agent-")).collect()
    };
    assert_eq!(live.parts()[..3], ["run", "phase-0", "phase-1"]);
    // The one that runs, the one that failed, then the others as they were called.
    assert_eq!(agents(&mut live), [0, 9, 1, 2, 3, 4, 5, 6].map(|ix| format!("agent-{ix}")));
    for label in [
        "review · running · 8 done · 1 failed · 1 running · 1 queued · 10 spawned · $0.0300",
        "Done scan 0/0 2.5s",
        "Running fix 9/11 1 failed",
        "Failed worker bed 9 fix 2× $0.0100 1.2s",
        "3 more agents",
        "2 earlier log lines",
    ] {
        assert!(live.shows(label), "{label}");
    }

    let top = live.top_of("s:more-agents");
    live.press("s:more-agents:line");
    assert_eq!((agents(&mut live).len(), live.top_of("s:more-agents")), (11, top));
    live.press("s:earlier-logs:line");
    let parts = live.parts();
    assert_eq!(parts[parts.len() - 3..], ["earlier-logs", "log", "recent-log"]);

    // Both stay as they are when the run ends.
    live.finish(script("done", 0, json!({ "startedAt": 0, "endedAt": 4000 })));
    assert_eq!(agents(&mut live).len(), 11);
    let parts = live.parts();
    assert_eq!(parts[parts.len() - 4..], ["earlier-logs", "log", "recent-log", "result"]);
    live.press("s:more-agents:line");
    assert_eq!(agents(&mut live).len(), 8);
}

#[gpui::test]
fn what_is_read_stays_in_place_when_a_queued_agent_starts(cx: &mut TestAppContext) {
    let script = |running: Option<usize>| {
        let agents = (0..60).map(|ix| {
            let status = match ix {
                _ if Some(ix) == running => "running",
                59 => "queued",
                _ => "done",
            };
            json!({ "id": ix, "agent": "worker", "label": format!("bed {ix}"), "status": status })
        });
        script("running", 0, json!({ "agents": agents.collect::<Vec<_>>() }))
    };
    let mut live = Live::start(&[user("Go")], cx);
    live.spawn(json!({ "script": "return 1" }));
    live.update(script(None));
    live.click("s");
    live.press("s:more-agents:line");
    let place = live.place_of("s:agent-20");
    live.read_from(place, 5.);
    let top = live.top_of("s:agent-21");
    live.update(script(Some(59)));
    assert_eq!(live.place_of("s:agent-59"), live.place_of("s:agent-0") - 1, "first of all");
    assert_eq!((live.place_of("s:agent-20"), live.top_of("s:agent-21")), (place + 1, top));
}

#[gpui::test]
fn what_is_over_isnt_made_again_while_more_comes(cx: &mut TestAppContext) {
    let mut live = Live::start(&[user("Go")], cx);
    live.spawn(json!({ "tasks": [{}, {}] }));
    live.click("s");
    live.finish(parallel(vec![agent("ant", 3, true), agent("bee", 3, true)]));
    // The rows' own data, by its address.
    let made = |live: &mut Live| -> Vec<usize> {
        live.conversation(|conversation| {
            let address = |row: &Row| match &row.kind {
                RowKind::Part { view, .. } => Some(Rc::as_ptr(view) as *const () as usize),
                RowKind::Footer { stats, .. } => Some(Rc::as_ptr(stats) as usize),
                _ => None,
            };
            rows(conversation).filter_map(address).collect()
        })
    };
    let more = json!({ "type": "bash_output", "id": "x", "delta": "more\n", "command": "make" });
    let parts = made(&mut live);
    assert!(parts.len() > 8);
    live.event(more.clone());
    assert_eq!(made(&mut live), parts);
    // Another result makes them anew, and so does what the reader opens.
    live.press("s:agent-0:task");
    assert_ne!(made(&mut live), parts);

    live.pi(json!({ "type": "agent_settled" }));
    let stats = made(&mut live);
    assert_eq!(stats.len(), 1);
    live.event(more);
    assert_eq!(made(&mut live), stats);
    live.commit(answer(9000, json!([text("Done.")])));
    assert_ne!(made(&mut live), stats);
}

#[gpui::test]
fn a_script_that_was_interrupted_runs_no_more(cx: &mut TestAppContext) {
    let mut live = Live::start(&[user("Go")], cx);
    live.spawn(json!({ "script": "return 1" }));
    live.update(script("running", 1, json!({})));
    live.click("s");
    let mut interrupted = script("running", 1, json!({}));
    interrupted["isError"] = json!(true);
    live.finish(interrupted);
    assert!(live.shows("review · running · 8 done · 2 failed · 0 running · 1 queued · 10 spawned · $0.0300"));
    assert!(live.shows("Done fix 10/11 2 failed"));
    assert!(live.shows("Failed worker bed 0 fix isolated 2× $0.0100"));
}

#[gpui::test]
fn a_script_that_was_refused_has_only_its_name(cx: &mut TestAppContext) {
    let mut live = Live::start(&[user("Go")], cx);
    live.spawn(json!({ "script": "return 1" }));
    let refused = json!({ "agents": [], "phases": [], "logs": [], "results": [] });
    live.finish(script("canceled", 0, refused));
    live.click("s");
    assert_eq!(live.parts(), ["run", "result"]);
    assert!(live.shows("review · canceled"));
}

#[gpui::test]
fn a_long_answer_of_an_agent_is_parsed_ahead(cx: &mut TestAppContext) {
    let mut live = Live::start(&[user("Go")], cx);
    live.spawn(json!({ "tasks": [{}, {}] }));
    live.click("s");
    let mut long = agent("ant", 60, true);
    let answer = "A paragraph of a long answer.\n\n".repeat(300);
    long["messages"].as_array_mut().unwrap().last_mut().unwrap()["content"][0]["text"] = json!(answer);
    live.finish(parallel(vec![long, agent("bee", 1, true)]));
    let end = live.place_of("s:agent-0:end");
    live.read_from(end - 38, 0.);
    let list = live.list();
    let is_below = |bounds: gpui_kit::Bounds<_>| bounds.top() > list.viewport_bounds().bottom();
    assert!(list.bounds_for_item(end).is_none_or(is_below));
    assert!(live.conversation(|conversation| conversation.view(&"s:agent-0:end:output".into()).is_some()));
    live.read_from(end, 0.);
    let height = list.bounds_for_item(end).unwrap().size.height;
    assert!(height > px(5000.), "{height}");
}
