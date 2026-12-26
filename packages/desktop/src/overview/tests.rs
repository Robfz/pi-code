use serde_json::{Value, json};

use super::*;

/// What the lists are made of, from JSON.
#[derive(Clone, Default)]
struct World {
    agents: HashMap<String, AgentInfo>,
    sessions: HashMap<String, SessionSummary>,
    branches: HashMap<String, String>,
    sidebar: SidebarView,
    opening: Option<Opening>,
}

impl World {
    fn new(agents: Value, sessions: Value) -> Self {
        let agents: Vec<AgentInfo> = serde_json::from_value(agents).unwrap();
        let sessions: Vec<SessionSummary> = serde_json::from_value(sessions).unwrap();
        Self {
            agents: agents.into_iter().map(|a| (a.id.clone(), a)).collect(),
            sessions: sessions.into_iter().map(|s| (s.file.clone(), s)).collect(),
            ..Self::default()
        }
    }

    fn overview(&self) -> Overview {
        let Self { agents, sessions, branches, sidebar, opening } = self;
        Overview::new(Source { agents, sessions, branches, sidebar, opening: opening.as_ref() })
    }

    /// The sidebar's rows as text, indented as they are.
    fn items(&self, current: Option<&str>) -> Vec<String> {
        self.overview().items(current).iter().map(text).collect()
    }
}

fn text(item: &Item) -> String {
    let current = |is_current| if is_current { "*" } else { "" };
    match item {
        Item::Heading(section) => format!("# {}", section.title()),
        Item::Group(group) => {
            let open = if group.collapsed { "+" } else { "-" };
            let start = group.start_in.as_ref().map(|place| format!(" (start {})", place.label));
            let marks: String = group.marks.iter().map(|mark| format!(" {}", mark.label())).collect();
            format!("{open} {}{}{marks}{}", group.label, start.unwrap_or_default(), current(group.is_current))
        }
        Item::Checkout(checkout) => {
            let missing = if checkout.missing { " missing" } else { "" };
            format!("  > {}{missing}", checkout.name)
        }
        Item::Row(item) => {
            let indent = "  ".repeat(item.depth.into());
            let rest = item.meta().rest;
            format!("{indent}{} [{rest}]{}", item.row.key, current(item.is_current))
        }
    }
}

fn layout(repo: &str, role: &str) -> Value {
    json!({ "repo": repo, "role": role, "main": format!("{repo}/main"), "worktrees": repo })
}

/// A session with the prompt on the `day`th.
fn session(file: &str, cwd: &str, day: u32) -> Value {
    json!({ "file": file, "cwd": cwd, "createdAt": "2026-01-01T00:00:00Z",
        "lastPromptAt": format!("2026-01-{day:02}T00:00:00Z") })
}

fn session_in(file: &str, cwd: &str, day: u32, repo: &str, role: &str) -> Value {
    let mut session = session(file, cwd, day);
    session["layout"] = layout(repo, role);
    session
}

fn agent(id: &str, file: &str, cwd: &str, attention: &str) -> Value {
    json!({ "id": id, "cwd": cwd, "status": "ready", "attention": attention, "sessionFile": file })
}

fn worktrees() -> World {
    let mut world = World::new(
        json!([agent("one", "1", "/x/app/fix", "none"), agent("two", "2", "/x/notes", "input")]),
        json!([
            session_in("1", "/x/app/fix", 9, "/x/app", "worktree"),
            session("2", "/x/notes", 5),
            session_in("3", "/x/app/main", 8, "/x/app", "main"),
            session_in("4", "/x/app/fix", 7, "/x/app", "worktree"),
        ]),
    );
    world.branches.insert("/x/app/fix".into(), "topic".into());
    world
}

#[test]
fn what_needs_the_user_or_runs_is_listed_twice() {
    assert_eq!(
        worktrees().items(Some("one")),
        [
            "# Needs you",
            "two [notes]",
            "# Active",
            "one [topic · app]*",
            "- app",
            "  > main",
            "    3 [main]",
            "  > fix",
            "    one [topic]*",
            "    4 [topic]",
            "- notes (start notes)",
            "  two []",
        ]
    );
}

#[test]
fn a_collapsed_group_says_what_it_hides() {
    let mut world = worktrees();
    world.sidebar.collapsed = vec!["/x/app".into(), "/x/notes".into()];
    let groups = |world: &World, current| world.items(current).split_off(4);
    assert_eq!(groups(&world, Some("one")), ["+ app*", "+ notes (start notes) Needs input"]);
    world.agents.get_mut("one").unwrap().is_streaming = true;
    assert_eq!(groups(&world, None), ["+ app Working", "+ notes (start notes) Needs input"]);
    // Also while a conversation in it is opened.
    world.opening = Some(Opening { key: Some("2".into()), cwd: "/x/notes".into() });
    assert_eq!(groups(&world, None)[1], "+ notes (start notes) Working Needs input");
}

#[test]
fn a_repository_without_worktrees_has_its_conversations_under_its_label() {
    let mut world = World::new(json!([]), json!([session_in("1", "/x/app/main", 2, "/x/app", "main")]));
    assert_eq!(world.items(None), ["- app (start app/main)", "  1 [main]"]);
    // One made in the container shows that the others aren't there.
    let container = serde_json::from_value(session_in("2", "/x/app", 1, "/x/app", "container")).unwrap();
    world.sessions.insert("2".into(), container);
    assert_eq!(world.items(None), ["- app", "  2 []", "  > main", "    1 [main]"]);
}

#[test]
fn a_pinned_repository_comes_first_also_without_conversations() {
    let mut world = worktrees();
    world.sidebar.pinned = vec!["/y/zoo".into(), "/y/app10".into(), "/y/App9".into()];
    world.sidebar.mains.insert("/y/zoo".into(), "/y/zoo/main".into());
    let items = world.items(None).split_off(4);
    assert_eq!(items[..4], ["- App9", "- app10", "- zoo (start zoo/main)", "- app"]);
}

#[test]
fn a_folder_that_is_gone_starts_and_resumes_nothing() {
    let mut gone = session("1", "/x/gone", 2);
    gone["missing"] = json!(true);
    let mut lost = session_in("2", "/x/app/lost", 1, "/x/app", "worktree");
    lost["layout"]["missing"] = json!(true);
    let mut world = World::new(json!([]), json!([gone, lost]));
    world.sidebar.collapsed = vec!["/x/gone".into()];
    assert_eq!(
        world.items(None),
        ["- gone", "  1 []", "- app", "  > main", "  > lost missing", "    2 [lost]"]
    );
    let overview = world.overview();
    assert!(!overview.row("1").unwrap().is_openable() && !overview.row("2").unwrap().is_openable());
    // While its agent runs, it can be opened.
    let running = serde_json::from_value(agent("one", "1", "/x/gone", "none")).unwrap();
    world.agents.insert("one".into(), running);
    assert!(world.overview().row("one").unwrap().is_openable());
}

#[test]
fn an_item_keeps_its_key_and_is_equal_while_it_looks_the_same() {
    let mut world = worktrees();
    let before = world.overview().items(None);
    assert_eq!(before, world.overview().items(None));
    let keys: HashSet<Key> = before.iter().map(Item::key).collect();
    assert_eq!(keys.len(), before.len());

    world.agents.get_mut("one").unwrap().session_name = Some("Renamed".into());
    let after = world.overview().items(None);
    assert!(before.iter().map(Item::key).eq(after.iter().map(Item::key)));
    let changed = before.iter().zip(&after).filter(|(before, after)| before != after);
    let changed: Vec<_> = changed.map(|(_, after)| after.key()).collect();
    let row = |section| Key::Row(section, "one".into());
    assert_eq!(changed, [row(Some(Section::Active)), row(None)]);
}

#[test]
fn an_exited_agent_does_not_run() {
    let mut world = worktrees();
    let exited = |world: &mut World, attention: &str| {
        let agent = world.agents.get_mut("one").unwrap();
        agent.status = "exited".into();
        agent.attention = attention.into();
        let overview = world.overview();
        let keys = |rows: &[Listed]| rows.iter().map(|l| l.row.key.to_string()).collect::<Vec<_>>();
        (keys(&overview.needs_you), keys(&overview.active), keys(&overview.running))
    };
    let two = vec!["two".to_owned()];
    assert_eq!(exited(&mut world, "none"), (two.clone(), vec![], two.clone()));
    assert_eq!(exited(&mut world, "failed"), (vec!["one".into(), "two".into()], vec![], two.clone()));
    // It works from when it is asked to start again.
    world.opening = Some(Opening { key: Some("one".into()), cwd: "/x/app/fix".into() });
    assert_eq!(exited(&mut world, "failed"), (two.clone(), vec![], two));
}

#[test]
fn names_are_sorted_as_people_do() {
    let mut names = ["b", "a10", "A9", "a-1", "a", "a09b", "_a", "é", "10", "9"];
    names.sort_by(|a, b| compare_names(a, b));
    assert_eq!(names, ["_a", "9", "10", "a", "a-1", "A9", "a09b", "a10", "b", "é"]);
}
