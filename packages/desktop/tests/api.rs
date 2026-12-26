//! Every request against a real server with fake pi.

mod harness;

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::thread;

use futures_lite::future::block_on;
use harness::Harness;
use pi_code_client::api::{Api, ApiError, DialogAnswer, DiffOf, Etag, Image, Revalidated, StreamingBehavior};
use pi_code_client::client::{Client, Update};
use pi_code_client::protocol::{
    EntryBody, FileStatus, PrState, RepoLayout, SidebarPatch, SidebarView, Snapshot, StreamFrame,
};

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
fn the_version_of_pi() {
    let harness = Harness::start(&["chat"]);
    assert!(!block_on(harness.api.pi_version()).unwrap().is_empty());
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
    harness.wait_for(id, |s| s.git_status.status().is_some_and(|git| git.branch.is_some()));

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
        Err(error) => {
            assert_eq!(error.code(), Some("container_folder"));
            assert_eq!(error.detail("main"), Some(format!("{projects}/repo/main").as_str()));
        }
        Ok(agent) => panic!("{agent:?}"),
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

/// An answer that isn't the one known, with its tag.
fn changed<T>(answer: Revalidated<T>) -> (T, Etag) {
    match answer {
        Revalidated::Changed { value, etag } => (value, etag.expect("the server tags it")),
        Revalidated::Unchanged => panic!("the same as before"),
    }
}

#[test]
fn diffs_branches_and_files() {
    let harness = Harness::start(&["review", "history"]);
    let (api, conversation) = (&harness.api, &harness.conversations[0]);
    let id = conversation.id();
    let of = |base: &str, uncommitted| DiffOf::Branch { base: base.into(), uncommitted };
    let status = |s: &Snapshot| s.git_status.status().cloned();
    let git = status(&harness.wait_for(id, |s| status(s).is_some())).unwrap();
    assert_eq!((git.branch.as_deref(), git.repo.as_deref()), (Some("feature/tokens"), Some("octo/repo")));

    let (diff, etag) = changed(block_on(api.git_diff(id, &DiffOf::Uncommitted, None)).unwrap());
    let file = |path: &str| diff.files.iter().find(|file| file.path == path).unwrap();
    assert!(diff.old_rev.is_some() && diff.new_rev.is_none());
    let hunks = |path: &str| file(path).patch.as_ref().unwrap().matches("\n@@ ").count();
    assert_eq!((file("src/parser.ts").status, hunks("src/parser.ts")), (FileStatus::Modified, 2));
    assert_eq!((file("docs/release notes.md").status, hunks("data/words.ts")), (FileStatus::Modified, 3));
    assert_eq!(file("src/notes.ts").status, FileStatus::Added);
    assert_eq!(file("src/old.ts").status, FileStatus::Deleted);
    assert_eq!(file("scratch/todo.txt").status, FileStatus::Untracked);
    let renamed = file("src/new-name.ts");
    assert_eq!((renamed.status, renamed.old_path.as_deref()), (FileStatus::Renamed, Some("src/old-name.ts")));
    assert!(file("assets/logo.png").binary && file("scratch/large.log").too_large);
    assert!(file("assets/logo.png").patch.is_none() && file("scratch/large.log").patch.is_none());

    let again = block_on(api.git_diff(id, &DiffOf::Uncommitted, Some(&etag))).unwrap();
    assert!(matches!(again, Revalidated::Unchanged));
    let (branch, _) = changed(block_on(api.git_diff(id, &of("main", false), Some(&etag))).unwrap());
    assert!(branch.old_rev.is_some() && branch.new_rev.is_some());
    let on_disk = |file: &&str| branch.files.iter().any(|f| f.path == **file && f.worktree_changed);
    assert_eq!(["src/parser.ts", "src/tokens.ts"].iter().filter(|file| on_disk(file)).count(), 1);
    let (whole, _) = changed(block_on(api.git_diff(id, &of("release/1.0", true), None)).unwrap());
    assert!(whole.new_rev.is_none() && whole.files.len() > diff.files.len());
    fs::write(format!("{}/scratch/todo.txt", conversation.cwd), "Something else.\n").unwrap();
    changed(block_on(api.git_diff(id, &DiffOf::Uncommitted, Some(&etag))).unwrap());
    let unknown = block_on(api.git_diff(id, &of("no such&branch", false), None));
    assert_eq!(unknown.as_ref().unwrap_err().to_string(), "unknown branch no such&branch");
    assert_eq!(refusal(unknown), (400, "invalid_body".into()));

    let branches = block_on(api.git_branches(id)).unwrap();
    assert_eq!(branches.default_branch.as_deref(), Some("main"));
    assert!(!branches.branches.contains(&"next".into()));
    block_on(api.git_fetch(id)).unwrap();
    assert!(block_on(api.git_branches(id)).unwrap().branches.contains(&"next".into()));
    let without_origin = block_on(api.git_fetch(harness.conversations[1].id()));
    assert_eq!(refusal(without_origin), (502, "git_failed".into()));

    let read = |path: &str, rev: Option<&str>, etag| api.file_content(id, path, rev, etag);
    let (notes, etag) = changed(block_on(read("docs/release notes.md", None, None)).unwrap());
    assert!(notes.content.unwrap().ends_with("- Tokens.\n") && notes.rev.is_none());
    assert!(matches!(
        block_on(read("docs/release notes.md", None, Some(&etag))).unwrap(),
        Revalidated::Unchanged
    ));
    let (committed, _) =
        changed(block_on(read("docs/release notes.md", diff.old_rev.as_deref(), Some(&etag))).unwrap());
    assert!(committed.content.unwrap().ends_with("- Nothing else.\n") && committed.rev == diff.old_rev);
    let (logo, _) = changed(block_on(read("assets/logo.png", None, None)).unwrap());
    let (log, _) = changed(block_on(read("scratch/large.log", None, None)).unwrap());
    assert!(logo.binary && logo.content.is_none() && log.too_large && log.content.is_none());
    assert_eq!(refusal(block_on(read("src/old.ts", None, None))), (404, "file_not_found".into()));
    assert_eq!(refusal(block_on(read("../elsewhere", None, None))), (400, "invalid_body".into()));

    fs::remove_dir_all(format!("{}/.git", conversation.cwd)).unwrap();
    let outside = block_on(api.git_diff(id, &DiffOf::Uncommitted, None));
    assert_eq!(refusal(outside), (404, "not_a_git_repo".into()));
}

#[test]
fn pull_requests() {
    let harness = Harness::start(&["review"]);
    let (api, conversation) = (&harness.api, &harness.conversations[0]);
    let id = conversation.id();
    let [open, merged, closed] = [7, 8, 9].map(|number| block_on(api.open_pr(id, number)).unwrap());
    assert_eq!([open.state, merged.state, closed.state], [PrState::Open, PrState::Merged, PrState::Closed]);
    assert_eq!((open.number, open.title.as_str()), (7, "Speed up the parser"));
    assert_eq!(block_on(api.open_pr(id, 7)).unwrap(), open);
    assert_eq!(refusal(block_on(api.open_pr(id, 5))), (404, "pr_not_found".into()));

    let (diff, etag) = changed(block_on(api.git_diff(id, &DiffOf::Pr(7), None)).unwrap());
    let paths: Vec<_> = diff.files.iter().map(|file| file.path.as_str()).collect();
    assert_eq!(paths, ["docs/release notes.md", "src/cache.ts", "src/parser.ts"]);
    assert!(open.head_sha.starts_with(diff.new_rev.as_deref().unwrap()));

    // The harness's stream isn't read here: the server's answers tell.
    let pushed = conversation.push_to_pr(7);
    block_on(api.poll_prs(id)).unwrap();
    let polled = block_on(api.open_pr(id, 7)).unwrap();
    assert!(polled.is_outdated() && !open.is_outdated());
    assert_eq!((&polled.head_sha, &polled.remote_head_sha), (&open.head_sha, &pushed));
    conversation.edit_pr(7, "title", "Another title");
    let refreshed = block_on(api.refresh_pr(id, 7)).unwrap();
    assert_eq!((refreshed.title.as_str(), &refreshed.head_sha), ("Another title", &pushed));
    let (diff, _) = changed(block_on(api.git_diff(id, &DiffOf::Pr(7), Some(&etag))).unwrap());
    assert_eq!(diff.files.len(), 4);

    block_on(api.close_pr(id, 7)).unwrap();
    assert_eq!(refusal(block_on(api.refresh_pr(id, 7))), (404, "pr_not_found".into()));
    assert_eq!(refusal(block_on(api.git_diff(id, &DiffOf::Pr(7), None))), (404, "pr_not_found".into()));
    conversation.git(&["remote", "remove", "origin"]);
    assert_eq!(refusal(block_on(api.open_pr(id, 7))), (400, "not_a_github_repo".into()));
}

/// What `find` finds in the next frame that has it.
fn next<T>(updates: &async_channel::Receiver<Update>, mut find: impl FnMut(StreamFrame) -> Option<T>) -> T {
    loop {
        if let Update::Frame { frame, .. } = updates.recv_blocking().unwrap()
            && let Some(found) = find(*frame)
        {
            return found;
        }
    }
}

#[test]
fn the_sidebar_is_shared_by_every_client() {
    let harness = Harness::start(&["layout", "history"]);
    let api = &harness.api;
    let main = &harness.titled("Plan the release").cwd;
    let repo = &harness.titled("Set up the repository").cwd;
    let (sender, updates) = async_channel::unbounded();
    let client = Client::new(api.clone(), sender);
    client.connect(None);
    let (sidebar, agents) = next(&updates, |frame| match frame {
        StreamFrame::Baseline { sidebar, agents, .. } => Some((sidebar, agents)),
        _ => None,
    });
    assert_eq!(sidebar, SidebarView::default());
    let layout = agents.iter().find(|agent| agent.cwd == *main).unwrap().layout.clone().unwrap();
    let expected = RepoLayout {
        repo: repo.clone(),
        role: "main".into(),
        main: main.clone(),
        worktrees: repo.clone(),
        missing: false,
    };
    assert_eq!(layout, expected);

    let mut patch = SidebarPatch::pin(repo, true);
    patch.merge(SidebarPatch::collapse(repo, true));
    patch.merge(SidebarPatch::collapse("/not/there", true));
    let changed = block_on(api.patch_sidebar(&patch)).unwrap();
    assert_eq!((&changed.pinned, &changed.collapsed), (&vec![repo.clone()], &vec![repo.clone()]));
    assert_eq!(changed.mains, HashMap::from([(repo.clone(), main.clone())]));
    let told = next(&updates, |frame| match frame {
        StreamFrame::Sidebar { sidebar } => Some(sidebar),
        _ => None,
    });
    assert_eq!(told, changed);

    let changed = block_on(api.patch_sidebar(&SidebarPatch::collapse(repo, false))).unwrap();
    assert!(changed.collapsed.is_empty() && changed.pinned == [repo.clone()]);
    let relative = block_on(api.patch_sidebar(&SidebarPatch::pin("p-1", true)));
    assert_eq!(refusal(relative), (400, "invalid_body".into()));
}

#[test]
fn worktrees_are_made_and_removed() {
    let harness = Harness::start(&["layout", "dot-worktrees"]);
    let api = &harness.api;
    let repo = &harness.titled("Set up the repository").cwd;
    let agent = block_on(api.create_worktree(repo, "speed", Some("dev/speed"))).unwrap();
    assert_eq!(agent.cwd, format!("{repo}/speed"));
    assert_eq!(agent.layout.unwrap().role, "worktree");
    harness.wait_for(&agent.id, |s| {
        s.agent.status == "ready"
            && s.git_status.status().is_some_and(|git| git.branch.as_deref() == Some("dev/speed"))
    });
    let taken = block_on(api.create_worktree(repo, "speed", None));
    assert_eq!(refusal(taken), (409, "worktree_exists".into()));
    let taken = block_on(api.create_worktree(repo, "faster", Some("dev/speed")));
    assert_eq!(refusal(taken), (409, "branch_exists".into()));
    let odd = block_on(api.create_worktree(repo, "../out", None));
    assert_eq!(refusal(odd), (400, "invalid_body".into()));

    block_on(api.remove_worktree(&agent.cwd, false)).unwrap();
    assert!(!Path::new(&agent.cwd).exists());
    assert_eq!(refusal(block_on(api.ack_agent(&agent.id))), (404, "agent_not_found".into()));

    // One with changes is kept, with its conversations, unless it is forced.
    let dirty = harness.titled("Write the docs");
    let refused = block_on(api.remove_worktree(&dirty.cwd, false));
    assert_eq!(refusal(refused), (409, "worktree_dirty".into()));
    assert!(dirty.has_file() && Path::new(&dirty.cwd).exists());
    block_on(api.remove_worktree(&dirty.cwd, true)).unwrap();
    assert!(!dirty.has_file() && !Path::new(&dirty.cwd).exists());
    let gone = harness.titled("Try another cache");
    assert!(gone.has_file());
    block_on(api.remove_worktree(&gone.cwd, false)).unwrap();
    assert!(!gone.has_file());
    let main = &harness.titled("Plan the release").cwd;
    assert_eq!(refusal(block_on(api.remove_worktree(main, true))), (400, "not_a_worktree".into()));

    let beside = &harness.conversations.iter().rfind(|c| c.id.is_some()).unwrap().cwd;
    let agent = block_on(api.create_worktree(beside, "speed", None)).unwrap();
    assert_eq!(agent.cwd, format!("{beside}.worktrees/speed"));
    harness.wait_for(&agent.id, |s| s.agent.status == "ready");
}

#[test]
fn a_session_is_deleted_with_its_agent() {
    let harness = Harness::start(&["chat:2", "past-session"]);
    let api = &harness.api;
    let [running, other, past] = [0, 1, 2].map(|ix| &harness.conversations[ix]);
    block_on(api.delete_session(&running.session_file)).unwrap();
    assert!(!running.has_file() && other.has_file());
    assert_eq!(refusal(block_on(api.ack_agent(running.id()))), (404, "agent_not_found".into()));
    block_on(api.delete_session(&past.session_file)).unwrap();
    assert!(!past.has_file());
    block_on(api.delete_session(&past.session_file)).unwrap();
    let readme = format!("{}/README.md", other.cwd);
    assert_eq!(refusal(block_on(api.delete_session(&readme))), (400, "session_not_listed".into()));
    assert!(Path::new(&readme).exists());
}

#[test]
fn the_leaf_goes_to_another_entry_of_the_tree() {
    let harness = Harness::start(&["tree"]);
    let (api, id) = (&harness.api, harness.conversations[0].id());
    let transcript = harness.snapshot(id).transcript;
    assert_eq!((transcript.entries.len(), transcript.leaf_id.as_deref()), (18, Some("t0000018")));
    let times: Vec<i64> = transcript.entries.iter().map(|entry| entry.at).collect();
    assert!(times[0] > 0 && times.is_sorted());

    let there = block_on(api.navigate_tree(id, "t0000008", false)).unwrap();
    assert_eq!((there.cancelled, there.leaf_id.as_deref()), (false, Some("t0000008")));
    assert_eq!(harness.snapshot(id).seq, there.seq.unwrap());
    let same = block_on(api.navigate_tree(id, "t0000008", false)).unwrap();
    assert!(same.cancelled);
    // To before a user message, whose text goes to the composer, with a summary of what is left.
    let summarized = block_on(api.navigate_tree(id, "t0000012", true)).unwrap();
    let snapshot = harness.snapshot(id);
    let summary = snapshot.transcript.entries.last().unwrap();
    assert!(matches!(summary.body, EntryBody::BranchSummary { .. }));
    assert_eq!(
        (summary.parent_id.as_deref(), &summarized.leaf_id),
        (Some("t0000011"), &Some(summary.id.clone()))
    );
    assert_eq!(snapshot.live.editor_text.unwrap().text, "Bound its size");
    assert_eq!(refusal(block_on(api.navigate_tree(id, "none", false))), (400, "invalid_body".into()));

    block_on(api.prompt(id, "hang", &[], None)).unwrap();
    harness.wait_for(id, |s| s.agent.is_streaming);
    assert_eq!(refusal(block_on(api.navigate_tree(id, "t0000002", false))), (409, "agent_busy".into()));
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
