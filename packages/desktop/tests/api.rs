//! Every request against a real server with fake pi.

mod harness;

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

use futures_lite::future::block_on;
use harness::Harness;
use pi_code_client::api::{Api, ApiError, DialogAnswer, Image, StreamingBehavior};
use pi_code_client::client::{Client, Update};
use pi_code_client::protocol::{Snapshot, StreamFrame};

/// The status and code of a refusal.
fn refusal<T>(result: Result<T, ApiError>) -> (u16, String) {
    match result {
        Err(ApiError::Response { status, code, .. }) => (status, code),
        Err(error) => panic!("{error:?}"),
        Ok(_) => panic!("the request succeeded"),
    }
}

fn is_idle_after_run(snapshot: &Snapshot) -> bool {
    !snapshot.agent.is_streaming && !snapshot.transcript.entries.is_empty()
}

#[test]
fn prompt_steer_and_follow_up() {
    let harness = Harness::start(&["steer-followup"]);
    let (api, conversation) = (&harness.api, &harness.conversations[0]);
    let id = conversation.id();
    block_on(api.prompt(id, conversation.prompt(), &[], None)).unwrap();
    harness.wait_for(id, |s| s.agent.is_streaming);

    let refused = block_on(api.prompt(id, "Now?", &[], None));
    assert_eq!(refusal(refused), (400, "streaming_behavior_required".into()));

    block_on(api.steer(id, "Also read a.txt after the sleeps.", &[])).unwrap();
    block_on(api.follow_up(id, "Then reply FOLLOWUP-OK.", &[])).unwrap();
    let queue = harness.wait_for(id, |s| !s.live.queue.follow_up.is_empty()).live.queue;
    assert_eq!(queue.steering, ["Also read a.txt after the sleeps."]);

    block_on(api.prompt(id, "Keep it short.", &[], Some(StreamingBehavior::Steer))).unwrap();
    harness.wait_for(id, is_idle_after_run);
}

#[test]
fn prompt_with_an_image_and_abort() {
    let harness = Harness::start(&["abort"]);
    let (api, conversation) = (&harness.api, &harness.conversations[0]);
    let id = conversation.id();
    let image = Image { data: "aGk=".into(), mime_type: "image/png".into() };
    block_on(api.prompt(id, conversation.prompt(), &[image], None)).unwrap();
    harness.wait_for(id, |s| s.agent.is_streaming);
    block_on(api.abort(id)).unwrap();
    harness.wait_for(id, is_idle_after_run);
}

#[test]
fn models_name_queue_and_bash() {
    let harness = Harness::start(&["dev/commands.jsonl"]);
    let (api, id) = (&harness.api, harness.conversations[0].id());

    let models = block_on(api.available_models(id)).unwrap();
    let sonnet = models.iter().find(|m| m.id == "claude-sonnet-4-5").unwrap();
    assert_eq!(sonnet.provider, "anthropic");
    let model = block_on(api.set_model(id, &sonnet.provider, &sonnet.id)).unwrap();
    assert_eq!(model.id, sonnet.id);

    let levels = block_on(api.available_thinking_levels(id)).unwrap();
    assert!(levels.contains(&"high".into()));
    block_on(api.set_thinking_level(id, "high")).unwrap();
    block_on(api.set_session_name(id, "Renamed")).unwrap();
    let snapshot = harness.wait_for(id, |s| s.agent.session_name.as_deref() == Some("Renamed"));
    let state = snapshot.state.unwrap();
    assert_eq!(state.model.unwrap().id, sonnet.id);
    assert_eq!(state.thinking_level.as_deref(), Some("high"));

    let queue = block_on(api.clear_queue(id)).unwrap();
    assert_eq!(queue.steering, ["Also check the tests."]);
    assert_eq!(queue.follow_up, ["Then summarize."]);

    let run = block_on(api.bash(id, "sleep 60", true)).unwrap();
    let live = harness.wait_for(id, |s| s.live.bash.get(&run).is_some_and(|r| r.output == "waiting\n")).live;
    assert_eq!(live.bash[&run].exclude_from_context, Some(true));
    block_on(api.abort_bash(id)).unwrap();
    harness.wait_for(id, |s| s.live.bash.get(&run).is_none_or(|r| r.done.is_some()));
}

#[test]
fn slash_commands_and_new_sessions() {
    let harness = Harness::start(&["dev/composer.jsonl"]);
    let (api, id) = (&harness.api, harness.conversations[0].id());
    let commands = block_on(api.commands(id)).unwrap();
    let commands: Vec<_> = commands.iter().map(|c| (c.name.as_str(), c.source.as_str())).collect();
    assert!(commands.contains(&("skill:review", "skill")));
    assert_eq!(block_on(api.last_assistant_text(id)).unwrap(), None);

    // What the recording has before the new sessions.
    block_on(api.prompt(id, "Go", &[], None)).unwrap();
    harness.wait_for(id, |s| s.live.run.active);
    block_on(api.prompt(id, "Faster", &[], Some(StreamingBehavior::Steer))).unwrap();
    block_on(api.prompt(id, "Then stop", &[], Some(StreamingBehavior::FollowUp))).unwrap();
    block_on(api.clear_queue(id)).unwrap();
    block_on(api.abort(id)).unwrap();

    assert!(block_on(api.clone_session(id)).unwrap(), "cancelled");
    assert!(!block_on(api.new_session(id)).unwrap(), "not cancelled");
}

#[test]
fn compact() {
    let harness = Harness::start(&["compaction"]);
    let (api, conversation) = (&harness.api, &harness.conversations[0]);
    let id = conversation.id();
    block_on(api.prompt(id, conversation.prompt(), &[], None)).unwrap();
    harness.wait_for(id, is_idle_after_run);

    let error = block_on(api.compact(id, None)).unwrap_err();
    assert_eq!(error.code(), Some("pi_error"));
    assert_eq!(error.to_string(), "Nothing to compact (session too small)");

    for _ in 0..3 {
        block_on(api.bash(id, "seq 1 2100", false)).unwrap();
    }
    block_on(api.prompt(id, "What is 2+2?", &[], None)).unwrap();
    harness.wait_for(id, is_idle_after_run);
    let compacted = block_on(api.compact(id, Some("Keep the codeword."))).unwrap();
    assert!(compacted.summary.contains("PINEAPPLE"));
    assert!(compacted.tokens_before > 0.);
}

#[test]
fn stats_fork_and_clone() {
    let harness = Harness::start(&["dev/session.jsonl"]);
    let (api, id) = (&harness.api, harness.conversations[0].id());
    let stats = block_on(api.session_stats(id)).unwrap();
    assert_eq!((stats.user_messages, stats.cost), (2, 1.284));
    let snapshot = harness.snapshot(id);
    assert_eq!(snapshot.stats.unwrap().context_usage.unwrap().percent, Some(42.1));
    assert!(harness.wait_for(id, |s| s.git_status.is_some()).git_status.unwrap().branch.is_some());

    let messages = block_on(api.fork_messages(id)).unwrap();
    let last = messages.last().unwrap();
    let fork = block_on(api.fork(id, &last.entry_id)).unwrap();
    assert!(!fork.cancelled);
    assert_eq!(fork.text, last.text);
    let forked = harness.snapshot(id);
    assert!(forked.agent.session_file.unwrap().ends_with("/forked.jsonl"));
    assert_eq!(forked.transcript.leaf_id.as_deref(), Some("a1"));

    assert!(!block_on(api.clone_session(id)).unwrap());
    assert!(harness.snapshot(id).agent.session_file.unwrap().ends_with("/cloned.jsonl"));
    assert_eq!(refusal(block_on(api.clone_session(id))), (502, "pi_error".into()));
}

#[test]
fn dialogs() {
    let harness = Harness::start(&["extension-dialog"]);
    let (api, conversation) = (&harness.api, &harness.conversations[0]);
    let id = conversation.id();
    // Resolves once the extension command is done with its dialogs.
    let prompt = api.prompt(id, conversation.prompt(), &[], None);
    let answers = [
        ("select", DialogAnswer::Value("banana".into())),
        ("confirm", DialogAnswer::Confirmed(true)),
        ("input", DialogAnswer::Value("hello".into())),
        ("editor", DialogAnswer::Cancelled),
    ];
    for (method, answer) in answers {
        let live =
            harness.wait_for(id, |s| s.live.dialogs.iter().any(|d| d.request["method"] == method)).live;
        let dialog = live.dialogs.iter().find(|d| d.request["method"] == method).unwrap();
        block_on(api.answer_dialog(id, dialog.request["id"].as_str().unwrap(), answer)).unwrap();
    }
    block_on(prompt).unwrap();
    let late = block_on(api.answer_dialog(id, "answered", DialogAnswer::Cancelled));
    assert_eq!(refusal(late), (404, "dialog_not_found".into()));
}

#[test]
fn agent_lifecycle() {
    let harness = Harness::start(&["history"]);
    let api = &harness.api;
    let projects = harness.conversations[0].cwd.rsplit_once('/').unwrap().0;

    // Project settings ask for trust. pi then exits: the harness has no fixture for this folder.
    let cwd = format!("{projects}/untrusted");
    fs::create_dir_all(format!("{cwd}/.pi")).unwrap();
    fs::write(format!("{cwd}/.pi/settings.json"), "{}").unwrap();
    let agent = block_on(api.open_agent(&cwd)).unwrap();
    assert_eq!((agent.cwd, agent.status.as_str()), (cwd, "awaiting_trust"));
    let id = &agent.id;
    assert_eq!(refusal(block_on(api.abort(id))), (409, "agent_busy".into()));
    assert_eq!(block_on(api.trust_agent(id, true)).unwrap().status, "starting");
    harness.wait_for(id, |s| s.agent.status == "exited");
    assert_eq!(refusal(block_on(api.abort(id))), (409, "agent_exited".into()));

    assert_eq!(block_on(api.restart_agent(id)).unwrap().id, *id);
    block_on(api.close_agent(id)).unwrap();
    assert_eq!(refusal(block_on(api.close_agent(id))), (404, "agent_not_found".into()));
    // Unescaped, these would ask for other routes.
    assert_eq!(refusal(block_on(api.close_agent("a/b?c"))), (404, "agent_not_found".into()));

    fs::create_dir_all(format!("{projects}/repo/main/.git")).unwrap();
    match block_on(api.open_agent(&format!("{projects}/repo"))) {
        Err(ApiError::Response { status: 400, code, details, .. }) => {
            assert_eq!(code, "container_folder");
            assert_eq!(details["main"], format!("{projects}/repo/main"));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn ack() {
    let harness = Harness::start(&["short-answer"]);
    let (api, conversation) = (&harness.api, &harness.conversations[0]);
    let id = conversation.id();
    block_on(api.prompt(id, conversation.prompt(), &[], None)).unwrap();
    harness.wait_for(id, |s| s.agent.attention == "finished");
    block_on(api.ack_agent(id)).unwrap();
    assert_eq!(harness.snapshot(id).agent.attention, "none");
}

#[test]
fn catalog() {
    let harness = Harness::start(&["past-session", "history"]);
    let (api, past) = (&harness.api, &harness.conversations[0]);

    let projects = block_on(api.list_projects()).unwrap();
    assert_eq!(projects.len(), 1);
    assert_eq!((projects[0].cwd.as_str(), projects[0].session_count), (past.cwd.as_str(), 1));
    assert!(projects[0].is_git_repo && projects[0].last_prompt_at.is_some());

    let sessions = block_on(api.list_sessions(None)).unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].file, past.session_file);
    assert_eq!(sessions[0].first_message, past.prompt);
    assert_eq!(sessions[0].owned_by, None);
    assert_eq!(block_on(api.list_sessions(Some(&past.cwd))).unwrap().len(), 1);
    assert!(block_on(api.list_sessions(Some("/elsewhere"))).unwrap().is_empty());
    assert_eq!(block_on(api.search_sessions("P-1")).unwrap()[0].cwd, past.cwd);
    assert!(block_on(api.search_sessions("p-1&cwd=")).unwrap().is_empty());

    let agent = block_on(api.open_session(&past.session_file)).unwrap();
    harness.wait_for(&agent.id, |s| s.agent.status == "ready");
    assert_eq!(block_on(api.open_session(&past.session_file)).unwrap().id, agent.id);
    assert_eq!(block_on(api.list_sessions(None)).unwrap()[0].owned_by, Some(agent.id));
    let missing = block_on(api.open_session(&format!("{}.jsonl", past.session_file)));
    assert_eq!(refusal(missing), (404, "session_not_found".into()));

    let odd = format!("{}/50% a&b #é+", past.cwd.rsplit_once('/').unwrap().0);
    fs::create_dir(&odd).unwrap();
    let dirs = block_on(api.list_dirs("~/projects/50% a&b #é+")).unwrap();
    assert_eq!(dirs.iter().map(|d| &d.path).collect::<Vec<_>>(), [&odd]);
    assert!(!dirs[0].is_git_repo && !dirs[0].has_sessions);

    let files = block_on(api.search_files(harness.conversations[1].id(), "lib/util")).unwrap();
    assert_eq!(files, ["src/lib/util.ts"]);
}

/// The API of a server that answers one request with `response` and hangs up.
fn answering(response: &'static str) -> Api {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let api = Api::new(&format!("http://{}", listener.local_addr().unwrap()));
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = stream.read(&mut [0; 4096]);
        let _ = stream.write_all(response.as_bytes());
    });
    api
}

#[test]
fn failures_without_an_answer_from_the_server() {
    let dropped = ["", "HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n{\"projects\":["];
    for response in dropped {
        let error = block_on(answering(response).list_projects()).unwrap_err();
        assert!(matches!(error, ApiError::Network(_)), "{error:?}");
    }
    let proxy = answering("HTTP/1.1 502 Bad Gateway\r\nContent-Length: 4\r\n\r\noops");
    assert_eq!(refusal(block_on(proxy.list_projects())), (502, "http_502".into()));
    let other = answering("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}");
    assert!(matches!(block_on(other.list_projects()), Err(ApiError::Decode { .. })));
}

#[test]
fn a_stopped_server() {
    let mut harness = Harness::start(&["history"]);
    let (sender, updates) = async_channel::unbounded();
    let client = Client::new(harness.api.clone(), sender);
    client.connect(None);
    let Ok(Update::Frame { frame, .. }) = updates.recv_blocking() else { panic!("no frame") };
    assert!(matches!(*frame, StreamFrame::Baseline { .. }));

    harness.stop();
    while !matches!(updates.recv_blocking().unwrap(), Update::Lost { .. }) {}
    let error = block_on(harness.api.ack_agent(harness.conversations[0].id())).unwrap_err();
    assert!(matches!(error, ApiError::Network(_)), "{error:?}");
}
