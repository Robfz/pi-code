//! The cases of the web's `palette-model.test.ts`.

use std::collections::HashMap;

use pi_code_client::overview::Source;
use pi_code_client::protocol::{AgentInfo, SessionSummary, SidebarView};
use serde_json::{Value, json};

use super::*;

fn index(agents: Value, sessions: Value) -> Index {
    let agents: Vec<AgentInfo> = serde_json::from_value(agents).unwrap();
    let sessions: Vec<SessionSummary> = serde_json::from_value(sessions).unwrap();
    Index::new(&Overview::new(Source {
        agents: &agents.into_iter().map(|agent| (agent.id.clone(), agent)).collect(),
        sessions: &sessions.into_iter().map(|session| (session.file.clone(), session)).collect(),
        branches: &HashMap::new(),
        sidebar: &SidebarView::default(),
        opening: None,
    }))
}

fn session(file: &str, cwd: &str, name: &str, hour: u32) -> Value {
    json!({ "file": file, "cwd": cwd, "name": name, "createdAt": "2026-01-01T00:00:00Z",
        "lastPromptAt": format!("2026-01-02T{hour:02}:00:00Z") })
}

fn session_in(file: &str, checkout: &str, role: &str, name: &str, hour: u32) -> Value {
    let repo = "/home/me/pi-code";
    let cwd = if role == "container" { repo.to_owned() } else { format!("{repo}/{checkout}") };
    let mut session = session(file, &cwd, name, hour);
    session["layout"] =
        json!({ "repo": repo, "role": role, "main": format!("{repo}/main"), "worktrees": repo });
    session
}

fn some() -> Index {
    index(
        json!([{ "id": "live", "cwd": "/home/me/dotfiles", "status": "ready", "attention": "none",
            "sessionName": "Tidy zsh", "startedAt": "2026-01-02T09:00:00Z" }]),
        json!([
            session_in("c", "", "container", "Layout notes", 1),
            session_in("m", "main", "main", "Release checklist", 5),
            session_in("w", "spike", "worktree", "Spike the parser", 7),
            session("d", "/home/me/dotfiles", "Parser for pi-code configs", 3),
        ]),
    )
}

fn keys(index: &Index, query: &str) -> Vec<String> {
    index.search(query).conversations.iter().map(|listed| listed.row.key.to_string()).collect()
}

fn folders(index: &Index, query: &str) -> Vec<String> {
    index.search(query).folders.iter().map(|place| place.label.to_string()).collect()
}

#[test]
fn without_a_query_the_latest_conversations_are_found_and_no_folders() {
    let index = some();
    for query in ["", "  "] {
        assert_eq!(keys(&index, query), ["live", "w", "m", "d", "c"]);
        assert!(folders(&index, query).is_empty());
    }
    let labels: Vec<_> =
        index.search("").conversations.iter().map(|listed| listed.folder.to_string()).collect();
    assert_eq!(labels, ["dotfiles", "pi-code/spike", "pi-code/main", "dotfiles", "pi-code"]);
}

#[test]
fn every_term_is_in_the_title_or_the_label_of_the_folder() {
    let index = some();
    assert_eq!(keys(&index, "ZSH"), ["live"]);
    assert_eq!(keys(&index, "  checklist\t"), ["m"]);
    assert_eq!(keys(&index, "release pi-code"), ["m"]);
    assert!(keys(&index, "release dotfiles").is_empty());
    assert!(keys(&index, "nothing like it").is_empty());
    assert_eq!(folders(&index, "spike"), ["pi-code/spike"]);
    assert_eq!(folders(&index, "pi main"), ["pi-code/main"]);
    // Not the folder that holds the checkouts.
    assert_eq!(folders(&index, "pi code"), ["pi-code/main", "pi-code/spike"]);
}

#[test]
fn what_is_in_the_title_comes_first() {
    let index = some();
    assert_eq!(keys(&index, "pi-code"), ["d", "w", "m", "c"]);
    assert_eq!(keys(&index, "parser"), ["w", "d"]);
}

#[test]
fn case_is_that_of_every_alphabet() {
    let index = index(json!([]), json!([session("s", "/home/me/ÜBUNG", "Größe ÄNDERN", 1)]));
    assert_eq!(keys(&index, "ändern übung"), ["s"]);
    assert_eq!(folders(&index, "Übung"), ["ÜBUNG"]);
}

#[test]
fn conversations_and_folders_have_a_limit() {
    let many = (0..80).map(|n| session(&format!("s{n}"), &format!("/home/me/folder-{n}"), "Task", 1));
    let index = index(json!([]), many.collect());
    assert_eq!(keys(&index, "").len(), RECENT);
    assert_eq!(keys(&index, "task").len(), MAX_CONVERSATIONS);
    assert_eq!(folders(&index, "folder").len(), MAX_FOLDERS);
}

#[test]
fn a_title_isnt_lost_to_later_ones_that_only_have_the_folder() {
    let mut sessions: Vec<_> =
        (0..60).map(|n| session(&format!("s{n}"), "/home/me/task", "Chore", 9)).collect();
    sessions.push(session("old", "/home/me/other", "Task list", 1));
    let index = index(json!([]), sessions.into());
    let found = keys(&index, "task");
    assert_eq!((found.len(), &*found[0]), (MAX_CONVERSATIONS, "old"));
}

#[test]
fn a_folder_can_be_gone_and_still_have_what_opens() {
    let mut gone = session("s", "/home/me/gone", "Old", 1);
    gone["missing"] = true.into();
    let agent = json!({ "id": "a", "cwd": "/home/me/gone", "status": "ready", "attention": "none",
        "sessionFile": "s" });
    let is_openable = |agents| {
        let index = index(agents, json!([gone]));
        let found = index.search("gone");
        assert!(found.folders[0].missing);
        found.folders[0].is_openable
    };
    assert!(!is_openable(json!([])));
    assert!(is_openable(json!([agent])));
}

#[test]
fn commands_go_by_their_title() {
    let titles = |query| commands(query).map(|listing| listing.title).collect::<Vec<_>>();
    let all = [
        "New conversation",
        "Previous conversation",
        "Next conversation",
        "Open file",
        "Toggle sidebar",
        "Toggle review",
        "Settings",
        "Keyboard shortcuts",
    ];
    assert_eq!(titles(""), all);
    assert_eq!(titles("CONV next"), ["Next conversation"]);
    assert!(titles("sidebar zzz").is_empty());
}
