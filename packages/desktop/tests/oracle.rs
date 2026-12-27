//! Compares with what the TypeScript code makes of the same: every state its reducers reach
//! (`oracle/generate.ts`), the references in texts (`oracle/refs.ts`), the lists of conversations
//! (`oracle/overview.ts`), the trees of sessions (`oracle/tree.ts`), and the palettes (`oracle/palettes.ts`).

use std::collections::HashMap;
use std::process::Command;

use pi_code_client::live::LiveState;
use pi_code_client::overview::{FolderKind, GroupKind, Listed, Opening, Overview, Source, Status};
use pi_code_client::protocol::{
    AgentInfo, Git, ServerEvent, SessionSummary, SidebarView, Snapshot, Transcript,
};
use pi_code_client::refs::{CodeRef, Ref, find_refs, format_code_ref, pr_ref_numbers};
use pi_code_client::session::Session;
use pi_code_client::tree::{Elbow, RowKind, SessionTree};
use pi_code_client::turns::{
    ActivityKind, CallStatus, Item, Step as TurnStep, StepKind, Turn, Turns, fold_steps, group_count_label,
    group_steps, live_steps,
};
use serde::Deserialize;
use serde::de::DeserializeOwned;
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

fn git(git: &Git) -> Value {
    match git {
        Git::Unread => json!("unread"),
        Git::NoRepository => Value::Null,
        Git::Repository(status) => json!(status),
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

/// What the script prints.
fn run<T: DeserializeOwned>(script: &str) -> T {
    let output =
        Command::new("node").arg(script).current_dir(env!("CARGO_MANIFEST_DIR")).output().expect("node runs");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn matches_the_typescript_reducers() {
    let cases: Vec<Case> = run("oracle/generate.ts");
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
                "gitStatus": git(&session.git_status),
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

#[derive(Deserialize)]
struct References {
    texts: Vec<TextCase>,
    refs: Vec<Written>,
}

#[derive(Deserialize)]
struct TextCase {
    text: String,
    lines: Vec<Found<Lines>>,
    prs: Vec<Found<Number>>,
    numbers: Vec<u32>,
}

/// A reference and its place in UTF-16.
#[derive(Deserialize)]
struct Found<T> {
    index: usize,
    length: usize,
    #[serde(flatten)]
    reference: T,
}

#[derive(Deserialize)]
struct Number {
    number: u32,
}

#[derive(Deserialize)]
struct Lines {
    path: String,
    start: Line,
    end: Line,
    rev: Option<String>,
}

/// JSON has null for JavaScript's Infinity.
type Line = Option<f64>;

#[derive(Deserialize)]
struct Written {
    #[serde(rename = "ref")]
    reference: Lines,
    text: Option<String>,
}

impl From<Lines> for CodeRef {
    fn from(Lines { path, start, end, rev }: Lines) -> Self {
        let [start, end] = [start, end].map(|line| line.map_or(u32::MAX, |line| line as u32));
        Self { path, start, end, rev }
    }
}

#[test]
fn matches_the_typescript_references() {
    let References { texts, refs } = run("oracle/refs.ts");
    let (mut lines_found, mut prs_found) = (0, 0);
    for TextCase { text, lines, prs, numbers } in texts {
        (lines_found, prs_found) = (lines_found + lines.len(), prs_found + prs.len());
        let lines = lines.into_iter().map(|f| (f.index, f.length, Ref::Lines(f.reference.into())));
        let prs = prs.into_iter().map(|f| (f.index, f.length, Ref::Pr(f.reference.number)));
        let mut expected: Vec<_> = lines.chain(prs).collect();
        expected.sort_by_key(|(index, ..)| *index);
        let utf16 = |text: &str| text.encode_utf16().count();
        let found = find_refs(&text).into_iter();
        let found = found.map(|(at, what)| (utf16(&text[..at.start]), utf16(&text[at]), what));
        assert_eq!(found.collect::<Vec<_>>(), expected, "{text:?}");
        assert_eq!(pr_ref_numbers(&text), numbers, "{text:?}");
    }
    assert!(lines_found > 1000 && prs_found > 1000, "{lines_found} and {prs_found}");
    for Written { reference, text } in refs {
        let reference = reference.into();
        assert_eq!(format_code_ref(&reference), text, "{reference:?}");
    }
}

#[derive(Deserialize)]
struct ListCase {
    source: ListSource,
    shown: Value,
}

#[derive(Deserialize)]
struct ListSource {
    agents: Vec<AgentInfo>,
    sessions: Vec<SessionSummary>,
    branches: HashMap<String, String>,
    sidebar: SidebarView,
    opening: Option<String>,
}

fn status(status: Status) -> &'static str {
    match status {
        Status::Input => "input",
        Status::Working => "working",
        Status::Failed => "failed",
        Status::Finished => "finished",
        Status::Closed => "closed",
        Status::Idle => "idle",
    }
}

/// The overview as `oracle/overview.ts` prints the web client's.
fn shown(overview: &Overview) -> Value {
    let kind = |kind: FolderKind| match kind {
        FolderKind::Plain => "folder",
        FolderKind::Container => "container",
        FolderKind::Main => "main",
        FolderKind::Worktree => "worktree",
    };
    let groups = overview.groups.iter().map(|group| {
        let folders = group.folders.iter().map(|folder| {
            json!({
                "cwd": &*folder.cwd, "label": &*folder.label, "kind": kind(folder.kind),
                "missing": folder.missing, "branch": folder.branch.as_deref(),
                "canStartIn": folder.can_start_in(),
                "rows": folder.rows.iter().map(|row| &*row.key).collect::<Vec<_>>(),
            })
        });
        json!({
            "path": &*group.path, "label": &*group.label,
            "nests": group.kind == GroupKind::Repository && group.nests_checkouts(),
            "marks": group.hidden_marks().into_iter().map(status).collect::<Vec<_>>(),
            "folders": folders.collect::<Vec<_>>(),
        })
    });
    let listed = |rows: &[Listed]| -> Vec<Value> {
        rows.iter().map(|listed| json!([&*listed.row.key, &*listed.folder])).collect()
    };
    let rows = overview.folders().flat_map(|folder| &folder.rows).map(|row| {
        let meta = row.meta(Some("outside"));
        json!({
            "key": &*row.key, "title": &*row.title, "status": status(row.status),
            "file": row.session_file.as_deref(),
            "recency": { "prompted": row.recency.prompted, "at": row.recency.at },
            "openable": row.is_openable(), "lead": meta.lead, "rest": meta.rest,
        })
    });
    let found = overview.folders().map(|folder| kind(overview.folder(&folder.cwd).unwrap().kind));
    json!({
        "groups": groups.collect::<Vec<_>>(),
        "needs": listed(&overview.needs_you),
        "active": listed(&overview.active),
        "running": listed(&overview.running),
        "rows": rows.collect::<Vec<_>>(),
        "found": found.collect::<Vec<_>>(),
    })
}

#[test]
fn matches_the_typescript_lists_of_conversations() {
    let cases: Vec<ListCase> = run("oracle/overview.ts");
    assert!(cases.len() >= 100);
    for (ix, ListCase { source, shown: expected }) in cases.into_iter().enumerate() {
        let ListSource { agents, sessions, branches, sidebar, opening } = source;
        // Only its row is compared: on the web the marks of its group come from the view.
        let opening = opening.map(|key| Opening { key: Some(key), cwd: "/elsewhere".into() });
        let overview = Overview::new(Source {
            agents: &agents.into_iter().map(|agent| (agent.id.clone(), agent)).collect(),
            sessions: &sessions.into_iter().map(|session| (session.file.clone(), session)).collect(),
            branches: &branches,
            sidebar: &sidebar,
            opening: opening.as_ref(),
        });
        let actual = shown(&overview);
        for (part, expected) in expected.as_object().unwrap() {
            assert_eq!(&actual[part], expected, "{part} of #{ix}");
        }
    }
}

#[test]
fn the_palettes_are_those_of_the_web_client() {
    let palettes: Value = serde_json::from_str(include_str!("../src/palettes.json")).unwrap();
    let is_same = palettes == run::<Value>("oracle/palettes.ts");
    assert!(is_same, "the web client's changed: node oracle/palettes.ts > src/palettes.json");
}

#[derive(Deserialize)]
struct TreeCase {
    transcript: Transcript,
    collapsed: Vec<String>,
    shown: Value,
}

#[test]
fn matches_the_typescript_trees() {
    let cases: Vec<TreeCase> = run("oracle/tree.ts");
    assert!(cases.len() >= 400);
    let mut hidden = 0;
    for (ix, TreeCase { transcript, collapsed, shown }) in cases.into_iter().enumerate() {
        let tree = SessionTree::new(&transcript.entries, transcript.leaf_id.as_deref());
        let rows = tree.shown(|id| collapsed.iter().any(|collapsed| collapsed == id));
        hidden += tree.rows().len() - rows.len();
        let row = |ix: usize| {
            let row = &tree.rows()[ix];
            let mut lines: Vec<bool> = tree.lines(ix).collect();
            lines.reverse();
            json!({
                "id": row.id(),
                "kind": match row.kind {
                    RowKind::User => "user",
                    RowKind::Assistant => "assistant",
                    RowKind::Compaction => "compaction",
                    RowKind::BranchSummary => "branch_summary",
                },
                "text": row.text(), "depth": row.depth, "children": row.children, "lines": lines,
                "elbow": row.elbow.map(|elbow| match elbow {
                    Elbow::First => "first",
                    Elbow::Mid => "mid",
                    Elbow::Last => "last",
                }),
                "linkUp": row.links_up, "onPath": row.on_path,
            })
        };
        let actual: Vec<Value> = rows.into_iter().map(row).collect();
        for (actual, expected) in actual.iter().zip(shown["rows"].as_array().unwrap()) {
            assert_eq!(actual, expected, "in #{ix}");
        }
        assert_eq!(actual.len(), shown["rows"].as_array().unwrap().len(), "in #{ix}");
        let current = tree.current().map(|row| tree.rows()[row].id());
        assert_eq!(json!(current), shown["current"], "in #{ix}");
    }
    assert!(hidden > 100, "{hidden}");
}
