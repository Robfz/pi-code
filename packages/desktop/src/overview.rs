//! The conversations as the lists show them: in groups of folders and repositories, with those that need the
//! user and the other running ones first, and what the sidebar has a row for (`items`). A port of the web's
//! `catalog/listing-groups.ts`, `sidebar/{sidebar-model,sidebar-list}.ts`, `lib/agent-status.ts` and the
//! protocol's `recency.ts`, without the filters; `tests/oracle.rs` compares.
//!
//! Titles, folders and branches are as the server has them, which is anyone's text: a view puts them on a
//! line through `visible`.

mod items;

use std::cmp::{Ordering, Reverse};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub use self::items::{CheckoutItem, GroupItem, Item, Key, Place, RowItem, Section};
use crate::protocol::{AgentInfo, RepoLayout, SessionSummary, SidebarView, epoch_ms_of};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Status {
    Input,
    Working,
    Failed,
    Finished,
    Closed,
    Idle,
}

impl Status {
    /// `working` is what is known of its run ahead of the agent's own state, or that it is being opened.
    pub fn of(agent: Option<&AgentInfo>, working: bool) -> Self {
        let state = agent.map(|agent| (agent.attention.as_str(), agent.status.as_str()));
        match state {
            Some(("input", _) | (_, "awaiting_trust")) => Self::Input,
            _ if working || agent.is_some_and(is_working) => Self::Working,
            Some(("failed", _)) => Self::Failed,
            Some(("finished", _)) => Self::Finished,
            None | Some((_, "exited")) => Self::Closed,
            Some(_) => Self::Idle,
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

fn is_working(agent: &AgentInfo) -> bool {
    agent.is_streaming || agent.status == "starting"
}

/// Whether its pi runs.
pub fn is_live(agent: &AgentInfo) -> bool {
    agent.status != "exited"
}

/// Where a conversation or project sorts; the greatest comes first. Only a prompt moves it up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Recency {
    pub prompted: bool,
    /// Epoch ms of the last prompt, else of the creation. Shown as the row's time.
    pub at: i64,
}

impl Recency {
    pub fn new(last_prompt_at: Option<&str>, created_at: &str) -> Self {
        Self { prompted: last_prompt_at.is_some(), at: epoch_ms_of(last_prompt_at.unwrap_or(created_at)) }
    }
}

/// The first line of the conversation's name, else of its session's name or first message.
pub fn conversation_title<'a>(name: Option<&'a str>, session: Option<&'a SessionSummary>) -> &'a str {
    let title = name.or_else(|| session.and_then(|s| s.name.as_deref().or(s.first_message.as_deref())));
    let line = title.and_then(|title| title.lines().next()).filter(|line| !line.is_empty());
    line.unwrap_or("New conversation")
}

/// The last segment of a path.
pub fn base_name(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().filter(|name| !name.is_empty()).unwrap_or("/")
}

/// The repo of a checkout, else the folder itself.
pub fn project_path<'a>(cwd: &'a str, layout: Option<&'a RepoLayout>) -> &'a str {
    layout.map_or(cwd, |layout| &layout.repo)
}

/// A checkout's folder name, or `main` when it is the repo's own folder.
pub fn checkout_name<'a>(repo: &str, cwd: &'a str) -> &'a str {
    if repo == cwd { "main" } else { base_name(cwd) }
}

/// The agent of a row.
#[derive(Clone, Debug, PartialEq)]
pub struct RowAgent {
    pub id: Arc<str>,
    /// Its pi runs. An exited agent's conversation opens by restarting it.
    pub live: bool,
    pub streaming: bool,
    /// It streams or starts.
    working: bool,
    /// Its status, whether or not it is being opened.
    status: Status,
}

/// A conversation: an agent's, or a session no agent has open.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The agent's id, else the session file.
    pub key: Arc<str>,
    pub agent: Option<RowAgent>,
    pub session_file: Option<Arc<str>>,
    pub title: Arc<str>,
    pub cwd: Arc<str>,
    /// The branch of its folder, else the name of its checkout.
    pub place: Option<Arc<str>>,
    /// Working while it is being opened.
    pub status: Status,
    pub recency: Recency,
    /// Its folder is gone.
    pub missing: bool,
}

/// The line under a conversation's title.
#[derive(Clone, Debug, PartialEq)]
pub struct Meta {
    /// In the colour of the row's status. It takes the place of the branch.
    pub lead: Option<&'static str>,
    pub rest: String,
}

impl Row {
    pub fn is_live(&self) -> bool {
        self.agent.as_ref().is_some_and(|agent| agent.live)
    }

    /// False when it would have to be resumed or restarted in a folder that is gone.
    pub fn is_openable(&self) -> bool {
        self.is_live() || !self.missing
    }

    /// `folder` is the label of its folder, where the row isn't listed under it.
    pub fn meta(&self, folder: Option<&str>) -> Meta {
        let lead = match self.status {
            Status::Input => Some("Waiting for you"),
            Status::Failed => Some("Failed"),
            _ => None,
        };
        let place = self.place.as_deref().filter(|_| lead.is_none());
        Meta { lead, rest: place.into_iter().chain(folder).collect::<Vec<_>>().join(" · ") }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum FolderKind {
    /// Not in a repository with worktrees.
    Plain,
    /// The folder that holds a repository's checkouts, itself outside of them.
    Container,
    Main,
    Worktree,
}

/// A folder with its conversations, the latest first.
#[derive(Clone, Debug)]
pub struct Folder {
    pub cwd: Arc<str>,
    /// Of a checkout, its name in the repository; else as `label`.
    pub name: Arc<str>,
    /// Of a checkout, `repository/checkout`.
    pub label: Arc<str>,
    pub kind: FolderKind,
    pub missing: bool,
    /// Its branch, while an agent runs there.
    pub branch: Option<Arc<str>>,
    /// A conversation in it is being opened or started.
    pub is_opening: bool,
    pub rows: Vec<Arc<Row>>,
}

impl Folder {
    /// Whether a conversation can start in it.
    pub fn can_start_in(&self) -> bool {
        self.kind != FolderKind::Container && !self.missing
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum GroupKind {
    Folder,
    /// A repository with worktrees, or laid out for them.
    Repository,
}

/// A folder on its own, or a repository's.
#[derive(Clone, Debug)]
pub struct Group {
    pub kind: GroupKind,
    /// The folder, or `RepoLayout::repo`: what pins and collapses it.
    pub path: Arc<str>,
    /// Its name, after its parent's when another group has the same.
    pub label: Arc<str>,
    pub pinned: bool,
    pub collapsed: bool,
    /// The folder. Of a repository its container, which can be without conversations, then its
    /// checkouts, the main one first.
    pub folders: Vec<Folder>,
}

impl Group {
    pub fn rows(&self) -> impl Iterator<Item = &Arc<Row>> {
        self.folders.iter().flat_map(|folder| &folder.rows)
    }

    pub fn main(&self) -> Option<&Folder> {
        self.folders.iter().find(|folder| folder.kind == FolderKind::Main)
    }

    /// The label of a folder that is gone doesn't collapse it.
    pub fn can_collapse(&self) -> bool {
        self.kind == GroupKind::Repository || !self.folders[0].missing
    }

    /// Whether the checkouts have rows of their own. The conversations of a repository with nothing but its
    /// main checkout are right under its label.
    pub fn nests_checkouts(&self) -> bool {
        self.folders.iter().any(|folder| match folder.kind {
            FolderKind::Container => !folder.rows.is_empty(),
            kind => kind == FolderKind::Worktree,
        })
    }

    /// What the label of the group says of its conversations while it is collapsed: whether one works, then
    /// the most urgent of what the others say.
    pub fn hidden_marks(&self) -> Vec<Status> {
        let agents = || self.rows().filter_map(|row| row.agent.as_ref());
        let works = agents().any(|agent| agent.working) || self.folders.iter().any(|f| f.is_opening);
        let mut urgent = [Status::Input, Status::Failed, Status::Finished].into_iter();
        let urgent = urgent.find(|status| agents().any(|agent| agent.status == *status));
        works.then_some(Status::Working).into_iter().chain(urgent).collect()
    }
}

/// A conversation listed outside its group, with a label that says where it is.
#[derive(Clone, Debug)]
pub struct Listed {
    pub row: Arc<Row>,
    pub folder: Arc<str>,
}

/// What is being opened: one conversation or folder at a time.
#[derive(Clone, Debug, PartialEq)]
pub struct Opening {
    /// The row that is resumed or restarted; None for a new conversation.
    pub key: Option<String>,
    pub cwd: String,
}

/// What the lists are made of.
#[derive(Clone, Copy)]
pub struct Source<'a> {
    pub agents: &'a HashMap<String, AgentInfo>,
    /// By session file.
    pub sessions: &'a HashMap<String, SessionSummary>,
    /// By folder.
    pub branches: &'a HashMap<String, String>,
    pub sidebar: &'a SidebarView,
    pub opening: Option<&'a Opening>,
}

#[derive(Clone, Debug, Default)]
pub struct Overview {
    /// Every conversation once. Pinned repositories first by label, also those without conversations, then
    /// the groups as their latest conversations.
    pub groups: Vec<Group>,
    /// Those that need input or failed, the latest first, with their group's label. They are in their
    /// groups too.
    pub needs_you: Vec<Listed>,
    /// The other running ones, in the same way.
    pub active: Vec<Listed>,
    /// All that run, the latest first, with their folder's label: the first nine are the ones that ⌘1–9 go to.
    pub running: Vec<Listed>,
}

/// A conversation on its way to a row.
struct Found<'a> {
    agent: Option<&'a AgentInfo>,
    session: Option<&'a SessionSummary>,
    key: &'a str,
    cwd: &'a str,
    layout: Option<&'a RepoLayout>,
    recency: Recency,
}

impl<'a> Source<'a> {
    /// Every agent, and every session that none has, the latest first.
    fn conversations(&self) -> Vec<Found<'a>> {
        let held: HashSet<&str> = self.agents.values().filter_map(|a| a.session_file.as_deref()).collect();
        let agents = self.agents.values().map(|agent| {
            let session = agent.session_file.as_ref().and_then(|file| self.sessions.get(file));
            Found {
                agent: Some(agent),
                session,
                key: &agent.id,
                cwd: &agent.cwd,
                // The session's is of the latest scan, which knows when the folder went missing.
                layout: session.and_then(|s| s.layout.as_ref()).or(agent.layout.as_ref()),
                recency: match session {
                    Some(session) => recency_of(session),
                    None => Recency::new(None, &agent.started_at),
                },
            }
        });
        let free = self.sessions.values().filter(|session| !held.contains(session.file.as_str()));
        let free = free.map(|session| Found {
            agent: None,
            session: Some(session),
            key: &session.file,
            cwd: &session.cwd,
            layout: session.layout.as_ref(),
            recency: recency_of(session),
        });
        let mut found: Vec<_> = agents.chain(free).collect();
        found.sort_unstable_by_key(|found| (Reverse(found.recency), found.agent.is_none(), found.key));
        found
    }

    fn row(&self, found: &Found) -> Row {
        let Found { agent, session, key, cwd, layout, recency } = *found;
        let is_opening = self.opening.is_some_and(|opening| opening.key.as_deref() == Some(key));
        let checkout = layout.filter(|layout| layout.role != "container");
        let checkout = || checkout.map(|layout| checkout_name(&layout.repo, cwd));
        let session_file = match agent {
            Some(agent) => agent.session_file.as_deref(),
            None => session.map(|session| session.file.as_str()),
        };
        Row {
            key: key.into(),
            agent: agent.map(|agent| RowAgent {
                id: agent.id.as_str().into(),
                live: is_live(agent),
                streaming: agent.is_streaming,
                working: is_working(agent),
                status: Status::of(Some(agent), false),
            }),
            session_file: session_file.map(Into::into),
            title: conversation_title(agent.and_then(|agent| agent.session_name.as_deref()), session).into(),
            cwd: cwd.into(),
            place: self.branches.get(cwd).map(String::as_str).or_else(checkout).map(Into::into),
            status: Status::of(agent, is_opening),
            recency,
            missing: session.is_some_and(|session| session.missing)
                || layout.is_some_and(|layout| layout.missing),
        }
    }

    /// A folder without its conversations, name and label.
    fn folder(&self, cwd: &str, kind: FolderKind) -> Folder {
        Folder {
            cwd: cwd.into(),
            name: Arc::default(),
            label: Arc::default(),
            kind,
            missing: false,
            branch: None,
            is_opening: self.opening.is_some_and(|opening| opening.cwd == cwd),
            rows: Vec::new(),
        }
    }

    fn group(&self, kind: GroupKind, path: &str) -> Group {
        let first = if kind == GroupKind::Folder { FolderKind::Plain } else { FolderKind::Container };
        let is_in = |paths: &[String]| paths.iter().any(|other| other == path);
        Group {
            kind,
            path: path.into(),
            label: Arc::default(),
            pinned: kind == GroupKind::Repository && is_in(&self.sidebar.pinned),
            collapsed: is_in(&self.sidebar.collapsed),
            folders: vec![self.folder(path, first)],
        }
    }
}

fn recency_of(session: &SessionSummary) -> Recency {
    Recency::new(session.last_prompt_at.as_deref(), &session.created_at)
}

impl Overview {
    pub fn new(source: Source) -> Self {
        let mut groups: Vec<Group> = Vec::new();
        // The place of each group, the main checkout of each repository, and the place of each checkout.
        let mut places: HashMap<(GroupKind, &str), usize> = HashMap::new();
        let mut mains: HashMap<&str, &str> = HashMap::new();
        let mut checkouts: HashMap<(&str, &str), usize> = HashMap::new();
        for found in source.conversations() {
            let row = Arc::new(source.row(&found));
            let kind = if found.layout.is_some() { GroupKind::Repository } else { GroupKind::Folder };
            let path = project_path(found.cwd, found.layout);
            let place = *places.entry((kind, path)).or_insert_with(|| {
                groups.push(source.group(kind, path));
                groups.len() - 1
            });
            let folders = &mut groups[place].folders;
            let folder = match found.layout {
                None => {
                    folders[0].missing |= row.missing;
                    0
                }
                Some(layout) => {
                    if !layout.main.is_empty() {
                        mains.entry(path).or_insert(&layout.main);
                    }
                    match layout.role.as_str() {
                        "container" => 0,
                        role => {
                            let folder = *checkouts.entry((path, found.cwd)).or_insert_with(|| {
                                let is_main = role == "main";
                                let kind = if is_main { FolderKind::Main } else { FolderKind::Worktree };
                                folders.push(source.folder(found.cwd, kind));
                                folders.len() - 1
                            });
                            folders[folder].missing |= layout.missing;
                            folder
                        }
                    }
                }
            };
            folders[folder].rows.push(row);
        }
        for repo in &source.sidebar.pinned {
            places.entry((GroupKind::Repository, repo)).or_insert_with(|| {
                groups.push(source.group(GroupKind::Repository, repo));
                groups.len() - 1
            });
        }
        // Every repository shows its main checkout, also one without conversations.
        for ((kind, path), place) in &places {
            let known = mains.get(path).copied();
            let main = known.or_else(|| source.sidebar.mains.get(*path).map(String::as_str));
            if let Some(main) = main.filter(|_| *kind == GroupKind::Repository)
                && !checkouts.contains_key(&(*path, main))
            {
                groups[*place].folders.push(source.folder(main, FolderKind::Main));
            }
        }
        for group in &mut groups {
            group.folders.sort_by_key(|folder| match folder.kind {
                FolderKind::Plain | FolderKind::Container => 0,
                FolderKind::Main => 1,
                FolderKind::Worktree => 2,
            });
        }
        label(&mut groups, source.branches);
        let (mut pinned, rest): (Vec<_>, Vec<_>) = groups.into_iter().partition(|group| group.pinned);
        pinned.sort_by(|a, b| compare_names(&a.label, &b.label));
        pinned.extend(rest);
        Self::of(pinned)
    }

    fn of(groups: Vec<Group>) -> Self {
        let mut overview = Self::default();
        for group in &groups {
            for folder in &group.folders {
                for row in &folder.rows {
                    let listed = |label: &Arc<str>| Listed { row: row.clone(), folder: label.clone() };
                    if row.is_live() {
                        overview.running.push(listed(&folder.label));
                    }
                    if matches!(row.status, Status::Input | Status::Failed) {
                        overview.needs_you.push(listed(&group.label));
                    } else if row.is_live() {
                        overview.active.push(listed(&group.label));
                    }
                }
            }
        }
        for rows in [&mut overview.needs_you, &mut overview.active, &mut overview.running] {
            rows.sort_by_key(|listed| Reverse(listed.row.recency));
        }
        overview.groups = groups;
        overview
    }

    /// Every folder, in the order of the groups.
    pub fn folders(&self) -> impl Iterator<Item = &Folder> {
        self.groups.iter().flat_map(|group| &group.folders)
    }

    /// The folder at `cwd`: a checkout rather than the container, as the main one can be the repository's own
    /// folder.
    pub fn folder(&self, cwd: &str) -> Option<&Folder> {
        self.groups.iter().find_map(|group| {
            let mut folders = group.folders.iter().rev();
            folders.find(|folder| &*folder.cwd == cwd)
        })
    }

    pub fn row(&self, key: &str) -> Option<&Arc<Row>> {
        self.folders().flat_map(|folder| &folder.rows).find(|row| &*row.key == key)
    }
}

/// The names of groups by their paths.
pub struct Labels(HashMap<Box<str>, usize>);

impl Labels {
    pub fn new<'a>(paths: impl Iterator<Item = &'a str>) -> Self {
        let mut names: HashMap<Box<str>, usize> = HashMap::new();
        for path in paths {
            *names.entry(base_name(path).into()).or_default() += 1;
        }
        Self(names)
    }

    /// The last segment of the path, after its parent's when another group has the same.
    pub fn of(&self, path: &str) -> String {
        let name = base_name(path);
        if self.0.get(name).is_none_or(|count| *count < 2) {
            return name.to_owned();
        }
        let parent = path.trim_end_matches('/').rsplit_once('/').map_or("", |(parent, _)| parent);
        format!("{}/{name}", base_name(parent))
    }
}

/// Names the groups and their folders, and says on which branch these are.
fn label(groups: &mut [Group], branches: &HashMap<String, String>) {
    let labels = Labels::new(groups.iter().map(|group| &*group.path));
    for group in groups {
        group.label = labels.of(&group.path).into();
        for folder in &mut group.folders {
            (folder.name, folder.label) = match folder.kind {
                FolderKind::Plain | FolderKind::Container => (group.label.clone(), group.label.clone()),
                FolderKind::Main | FolderKind::Worktree => {
                    let name = checkout_name(&group.path, &folder.cwd);
                    (name.into(), format!("{}/{name}", group.label).into())
                }
            };
            if folder.rows.iter().any(|row| row.is_live()) {
                folder.branch = branches.get(&*folder.cwd).map(|branch| branch.as_str().into());
            }
        }
        // Its label wouldn't open it again.
        group.collapsed &= group.can_collapse();
    }
}

/// Compares names as people sort them: without regard to case, and numbers by their value. For ASCII it is
/// the order of the web's `Intl.Collator`; a letter with an accent comes after all of those.
fn compare_names(a: &str, b: &str) -> Ordering {
    const MARKS: &str = " _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    // A number is one element, by its digits without leading zeros.
    let next = |chars: &mut std::iter::Peekable<std::str::Chars>| {
        let first = chars.next()?;
        if let Some(rank) = MARKS.find(first) {
            return Some((0, rank, String::new()));
        }
        if !first.is_ascii_digit() {
            return Some((2, 0, first.to_lowercase().collect()));
        }
        let mut digits = String::from(first);
        while let Some(digit) = chars.next_if(char::is_ascii_digit) {
            digits.push(digit);
        }
        let digits = digits.trim_start_matches('0');
        Some((1, digits.len(), digits.to_owned()))
    };
    loop {
        let (one, other) = (next(&mut a), next(&mut b));
        match one.cmp(&other) {
            Ordering::Equal if one.is_none() => return Ordering::Equal,
            Ordering::Equal => {}
            order => return order,
        }
    }
}

#[cfg(test)]
mod tests;
