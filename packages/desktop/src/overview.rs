//! The conversations as the sidebar lists them: a port of the web's `sidebar-model.ts`,
//! `sidebar-list.ts`, `agent-status.ts`, `recency.ts` and `time.ts`.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use gpui_kit::SharedString;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use pi_code_client::protocol::{AgentInfo, RepoLayout, SessionSummary};

use crate::store::conversation_title;
use crate::views::folder;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Status {
    Input,
    Working,
    Failed,
    Finished,
    Closed,
    Idle,
}

impl Status {
    fn of(agent: Option<&AgentInfo>) -> Self {
        let Some(agent) = agent else { return Self::Closed };
        match (agent.attention.as_str(), agent.status.as_str()) {
            ("input", _) | (_, "awaiting_trust") => Self::Input,
            (_, "starting") => Self::Working,
            _ if agent.is_streaming => Self::Working,
            ("failed", _) => Self::Failed,
            ("finished", _) => Self::Finished,
            (_, "exited") => Self::Closed,
            _ => Self::Idle,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Input => "Needs input",
            Self::Working => "Working",
            Self::Failed => "Failed",
            Self::Finished => "Finished",
            Self::Closed => "Closed",
            Self::Idle => "Idle",
        }
    }
}

/// Where a conversation or project sorts; the greatest comes first. Only a prompt moves it up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Recency {
    prompted: bool,
    /// Epoch ms of the last prompt, else of the creation. Shown as the row's time.
    pub at: i64,
}

impl Recency {
    pub fn new(last_prompt_at: Option<&str>, created_at: &str) -> Self {
        let at = last_prompt_at.unwrap_or(created_at);
        let at = at.parse::<Timestamp>().map_or(0, Timestamp::as_millisecond);
        Self { prompted: last_prompt_at.is_some(), at }
    }
}

/// The agent of a row.
#[derive(Clone, Debug, PartialEq)]
pub struct RowAgent {
    pub id: String,
    /// Its pi runs. An exited agent's conversation opens by restarting it.
    pub live: bool,
    pub streaming: bool,
}

/// A conversation: an agent's, or a session no agent has open.
#[derive(Clone, Debug)]
pub struct Row {
    /// The agent's id, else the session file.
    pub key: SharedString,
    pub agent: Option<RowAgent>,
    pub session_file: Option<String>,
    pub title: SharedString,
    /// Branch or checkout, and the project's label.
    pub place: SharedString,
    pub status: Status,
    pub recency: Recency,
    /// False when it has to be resumed in a folder that is gone.
    pub openable: bool,
}

/// Each conversation once, most recently prompted first in each section.
#[derive(Clone, Default)]
pub struct Overview {
    /// Needs input, or failed.
    pub needs_you: Vec<Row>,
    /// The other running agents.
    pub active: Vec<Row>,
    pub past: Vec<Row>,
}

impl Overview {
    pub fn new(
        agents: &HashMap<String, AgentInfo>,
        sessions: &HashMap<String, SessionSummary>,
        branches: &HashMap<String, String>,
    ) -> Self {
        let held: HashSet<&str> = agents.values().filter_map(|a| a.session_file.as_deref()).collect();
        let agents = agents.values().map(|agent| {
            let session = agent.session_file.as_ref().and_then(|file| sessions.get(file));
            (&agent.id, Some(agent), session, &agent.cwd)
        });
        let free = sessions.values().filter(|session| !held.contains(session.file.as_str()));
        let items: Vec<_> = agents.chain(free.map(|s| (&s.file, None, Some(s), &s.cwd))).collect();
        let layout_of = |agent: Option<&'_ AgentInfo>, session: Option<&'_ SessionSummary>| {
            session.and_then(|s| s.layout.clone()).or_else(|| agent.and_then(|a| a.layout.clone()))
        };

        let mut projects: HashMap<String, HashSet<String>> = HashMap::new();
        for (_, agent, session, cwd) in &items {
            let layout = layout_of(*agent, *session);
            let path = project_path(cwd, layout.as_ref());
            projects.entry(base_name(path).into()).or_default().insert(path.into());
        }

        let mut overview = Self::default();
        for (key, agent, session, cwd) in items {
            let layout = layout_of(agent, session);
            let path = project_path(cwd, layout.as_ref());
            let ambiguous = projects.get(base_name(path)).is_some_and(|paths| paths.len() > 1);
            let project = if ambiguous { folder(path) } else { base_name(path).into() };
            let status = Status::of(agent);
            let checkout = branches
                .get(cwd)
                .cloned()
                .or_else(|| layout.as_ref().filter(|l| l.role != "container").map(|l| checkout_name(l, cwd)));
            // The status takes the checkout's place.
            let checkout = checkout.filter(|_| !matches!(status, Status::Input | Status::Failed));
            let live = agent.is_some_and(|agent| agent.status != "exited");
            let missing = session.is_some_and(|s| s.missing) || layout.is_some_and(|l| l.missing);
            let row = Row {
                key: key.clone().into(),
                agent: agent.map(|agent| RowAgent {
                    id: agent.id.clone(),
                    live,
                    streaming: agent.is_streaming,
                }),
                session_file: agent
                    .map_or_else(|| session.map(|s| s.file.clone()), |agent| agent.session_file.clone()),
                title: conversation_title(agent.and_then(|a| a.session_name.as_deref()), session),
                place: checkout.into_iter().chain([project]).collect::<Vec<_>>().join(" · ").into(),
                status,
                recency: match session {
                    Some(session) => Recency::new(session.last_prompt_at.as_deref(), &session.created_at),
                    None => Recency::new(None, agent.map_or("", |agent| &agent.started_at)),
                },
                openable: live || !missing,
            };
            let section = match status {
                Status::Input | Status::Failed => &mut overview.needs_you,
                _ if live => &mut overview.active,
                _ => &mut overview.past,
            };
            section.push(row);
        }
        for rows in [&mut overview.needs_you, &mut overview.active, &mut overview.past] {
            rows.sort_by_cached_key(|row| (Reverse(row.recency), row.key.clone()));
        }
        overview
    }

    pub fn retain(&mut self, keep: impl Fn(&Row) -> bool) {
        for rows in [&mut self.needs_you, &mut self.active, &mut self.past] {
            rows.retain(&keep);
        }
    }
}

pub fn base_name(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or_default()
}

/// The repo of a checkout, else the folder itself.
fn project_path<'a>(cwd: &'a str, layout: Option<&'a RepoLayout>) -> &'a str {
    layout.map_or(cwd, |layout| &layout.repo)
}

/// A checkout's folder name, or `main` when it is the repo's own folder.
pub fn checkout_name(layout: &RepoLayout, cwd: &str) -> String {
    if layout.repo == cwd { "main".into() } else { base_name(cwd).into() }
}

pub fn now() -> i64 {
    Timestamp::now().as_millisecond()
}

/// "just now", "5m ago", "3h ago", "2d ago", then a date. Both are epoch ms.
pub fn relative_time(then: i64, now: i64) -> String {
    let round = |value: i64, unit: i64| (value + unit / 2) / unit;
    let seconds = round((now - then).max(0), 1000);
    if seconds < 45 {
        return "just now".into();
    }
    let minutes = round(seconds, 60);
    if minutes < 60 {
        return format!("{minutes}m ago");
    }
    let hours = round(minutes, 60);
    if hours < 24 {
        return format!("{hours}h ago");
    }
    let days = round(hours, 24);
    if days < 7 {
        return format!("{days}d ago");
    }
    let date = |ms| Timestamp::from_millisecond(ms).unwrap_or_default().to_zoned_datetime(TimeZone::system());
    let (then, now) = (date(then), date(now));
    let format = if then.year() == now.year() { "%b %-d" } else { "%b %-d, %Y" };
    then.strftime(format).to_string()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn agents(list: Value) -> HashMap<String, AgentInfo> {
        let agents: Vec<AgentInfo> = serde_json::from_value(list).unwrap();
        agents.into_iter().map(|a| (a.id.clone(), a)).collect()
    }

    fn sessions(list: Value) -> HashMap<String, SessionSummary> {
        let sessions: Vec<SessionSummary> = serde_json::from_value(list).unwrap();
        sessions.into_iter().map(|s| (s.file.clone(), s)).collect()
    }

    fn keys(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|row| row.key.as_ref()).collect()
    }

    #[test]
    fn sections_and_order() {
        let agents = agents(json!([
            { "id": "idle", "cwd": "/a", "status": "ready", "attention": "none", "sessionFile": "1" },
            { "id": "new", "cwd": "/a", "status": "ready", "attention": "none",
              "startedAt": "2026-01-09T00:00:00Z" },
            { "id": "finished", "cwd": "/a", "status": "ready", "attention": "finished", "sessionFile": "2" },
            { "id": "trust", "cwd": "/a", "status": "awaiting_trust", "attention": "input" },
            { "id": "crashed", "cwd": "/a", "status": "exited", "attention": "failed", "sessionFile": "3" },
            { "id": "exited", "cwd": "/a", "status": "exited", "attention": "none", "sessionFile": "4" },
        ]));
        let session = |file: &str, day: u32| {
            json!({ "file": file, "cwd": "/a", "createdAt": "2026-01-01T00:00:00Z",
                "lastPromptAt": format!("2026-01-0{day}T00:00:00Z") })
        };
        let sessions = sessions(json!([
            session("1", 2),
            session("2", 3),
            session("3", 5),
            session("4", 4),
            session("5", 6),
            { "file": "empty", "cwd": "/a", "createdAt": "2026-01-08T00:00:00Z" },
        ]));
        let overview = Overview::new(&agents, &sessions, &HashMap::new());
        assert_eq!(keys(&overview.needs_you), ["crashed", "trust"]);
        assert_eq!(keys(&overview.active), ["finished", "idle", "new"]);
        assert_eq!(keys(&overview.past), ["5", "exited", "empty"]);
    }

    #[test]
    fn places() {
        let layout = |repo: &str, role: &str| json!({ "repo": repo, "role": role });
        let sessions = sessions(json!([
            { "file": "folder", "cwd": "/x/tool", "createdAt": "" },
            { "file": "branch", "cwd": "/x/live", "createdAt": "" },
            { "file": "main", "cwd": "/x/app", "createdAt": "", "layout": layout("/x/app", "main") },
            { "file": "tree", "cwd": "/x/app.worktrees/fix", "createdAt": "", "missing": true,
              "layout": layout("/x/app", "worktree") },
            { "file": "twin", "cwd": "/y/tool", "createdAt": "" },
        ]));
        let branches = HashMap::from([("/x/live".into(), "topic".into())]);
        let overview = Overview::new(&HashMap::new(), &sessions, &branches);
        let row = |key: &str| overview.past.iter().find(|row| row.key == key).unwrap();
        assert_eq!(row("folder").place, "x/tool");
        assert_eq!(row("twin").place, "y/tool");
        assert_eq!(row("branch").place, "topic · live");
        assert_eq!(row("main").place, "main · app");
        assert_eq!(row("tree").place, "fix · app");
        assert!(row("main").openable && !row("tree").openable);
    }

    #[test]
    fn relative_times() {
        let now = "2026-06-15T12:00:00Z".parse::<Timestamp>().unwrap().as_millisecond();
        let ago = |seconds: i64| relative_time(now - seconds * 1000, now);
        assert_eq!(ago(-5), "just now");
        assert_eq!(ago(44), "just now");
        assert_eq!(ago(45), "1m ago");
        assert_eq!(ago(90 * 60), "2h ago");
        assert_eq!(ago(36 * 3600), "2d ago");
        assert_eq!(ago(10 * 86400), "Jun 5");
        assert_eq!(ago(300 * 86400), "Aug 19, 2025");
    }
}
