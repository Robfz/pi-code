//! What the lists of conversations do: open one by what it is, start one, pin and collapse, close, delete, and
//! remove a worktree. All of it goes on when the view that asked for it is gone. What it is about is an agent's
//! id, a session's file or a folder, never the place of a row.

use std::rc::Rc;

use gpui_kit::{Context, SharedString};
use pi_code_client::api::{ApiError, Pending};
use pi_code_client::overview::{Opening, Overview, Row, Source, is_live};
use pi_code_client::protocol::{AgentInfo, SidebarPatch, SidebarView};

use super::{OverviewChanged, Store};

/// Something that the user asked for in a list failed, for this reason.
pub struct Failed(pub String);

/// A new conversation, of this agent, was started here and is on screen: neither one that was there already, nor
/// one that the user left before it came.
pub struct Started(pub String);

/// The conversation that was on screen when its agent went: closed by another client, by the server or with
/// its worktree.
#[derive(Clone, Debug, PartialEq)]
pub struct Closed {
    pub agent: String,
    pub title: SharedString,
    pub cwd: String,
    /// None when it had no message yet, was never read, or went with its worktree.
    pub session_file: Option<String>,
}

/// A conversation to delete, as it is when the user is asked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeleteTarget {
    /// The session it has. It stands for the conversation, whatever its agent goes to meanwhile.
    file: Option<String>,
    /// What it goes by without one: pi writes none before the first message.
    agent: Option<String>,
    session_id: Option<String>,
}

impl DeleteTarget {
    pub fn agent(agent: &AgentInfo) -> Self {
        Self {
            file: agent.session_file.clone(),
            agent: Some(agent.id.clone()),
            session_id: agent.session_id.clone(),
        }
    }

    pub fn session(file: &str) -> Self {
        Self { file: Some(file.to_owned()), ..Self::default() }
    }
}

/// A conversation that this client is closing or deleting.
pub(super) struct Ending {
    id: u64,
    what: Ended,
    /// What it was, when it went from the screen before the answer.
    closed: Option<Closed>,
}

#[derive(Clone, PartialEq)]
enum Ended {
    Agent(String),
    Session(String),
}

impl Ended {
    fn is(&self, agent: Option<&str>, file: Option<&str>) -> bool {
        match self {
            Self::Agent(id) => agent == Some(id),
            Self::Session(ended) => file == Some(ended),
        }
    }
}

fn is_inside(folder: &str, path: &str) -> bool {
    path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

impl Store {
    /// The conversations as the lists show them. The same until the next `OverviewChanged`.
    pub fn overview(&self) -> Rc<Overview> {
        let mut overview = self.overview.borrow_mut();
        let made = overview.get_or_insert_with(|| {
            Rc::new(Overview::new(Source {
                agents: &self.agents,
                sessions: &self.sessions,
                branches: &self.branches,
                sidebar: self.sidebar.view(),
                opening: self.opening.as_ref(),
            }))
        });
        made.clone()
    }

    pub(super) fn overview_changed(&mut self, cx: &mut Context<Self>) {
        self.overview.take();
        cx.emit(OverviewChanged);
    }

    // -----------------------------------------------------------------------
    // Pins and collapsed groups

    #[cfg(test)]
    pub fn sidebar(&self) -> &SidebarView {
        self.sidebar.view()
    }

    /// Pins or unpins the repository `repo` (`Group::path`).
    pub fn set_pinned(&mut self, repo: &str, pinned: bool, cx: &mut Context<Self>) {
        self.change_sidebar(SidebarPatch::pin(repo, pinned), true, cx);
    }

    /// Collapses or opens the group at `path` (`Group::path`).
    pub fn set_collapsed(&mut self, path: &str, collapsed: bool, cx: &mut Context<Self>) {
        self.change_sidebar(SidebarPatch::collapse(path, collapsed), true, cx);
    }

    fn change_sidebar(&mut self, patch: SidebarPatch, is_asked_for: bool, cx: &mut Context<Self>) {
        let before = self.sidebar.view().clone();
        self.sidebar.change(patch, is_asked_for);
        self.send_sidebar(cx);
        self.sidebar_changed(&before, cx);
    }

    /// Tells of another view of the sidebar than the one `before`.
    fn sidebar_changed(&mut self, before: &SidebarView, cx: &mut Context<Self>) {
        if self.sidebar.view() != before {
            self.overview_changed(cx);
        }
    }

    fn send_sidebar(&mut self, cx: &mut Context<Self>) {
        let Some(patch) = self.sidebar.next() else { return };
        let request = self.api.patch_sidebar(&patch);
        cx.spawn(async move |this, cx| {
            let result = request.await;
            let _ = this.update(cx, |this, cx| {
                let (answer, error) = match result {
                    Ok(answer) => (Some(answer), None),
                    Err(error) => (None, Some(error)),
                };
                let before = this.sidebar.view().clone();
                let is_asked_for = this.sidebar.answered(answer);
                if let Some(error) = error.filter(|_| is_asked_for) {
                    cx.emit(Failed(error.to_string()));
                }
                this.send_sidebar(cx);
                this.sidebar_changed(&before, cx);
            });
        })
        .detach();
    }

    /// Opens the groups of the conversation on screen, once when it gets there: they can be collapsed over it
    /// after that.
    pub(super) fn expand_open(&mut self, cx: &mut Context<Self>) {
        let Some(conversation) = &self.conversation else {
            self.expanded = None;
            return;
        };
        // Where a new one is comes with the stream.
        let Some(agent) = self.agents.get(&conversation.agent_id) else { return };
        let session = agent.session_file.as_ref().and_then(|file| self.sessions.get(file));
        let layout = session.and_then(|session| session.layout.as_ref()).or(agent.layout.as_ref());
        let repo = layout.map(|layout| layout.repo.as_str());
        let expanded = self.expanded.as_ref();
        if expanded
            .is_some_and(|(id, cwd, other)| *id == agent.id && *cwd == agent.cwd && other.as_deref() == repo)
        {
            return;
        }
        let mut patch = SidebarPatch::default();
        for path in [Some(agent.cwd.as_str()), repo].into_iter().flatten() {
            if self.sidebar.view().collapsed.iter().any(|collapsed| collapsed == path) {
                patch.merge(SidebarPatch::collapse(path, false));
            }
        }
        self.expanded = Some((agent.id.clone(), agent.cwd.clone(), repo.map(str::to_owned)));
        if !patch.is_empty() {
            self.change_sidebar(patch, false, cx);
        }
    }

    // -----------------------------------------------------------------------
    // Opening

    /// What is being resumed, restarted or started. Nothing else is meanwhile.
    pub fn opening(&self) -> Option<&Opening> {
        self.opening.as_ref()
    }

    /// Opens a conversation by what it is by now: one that runs is shown, one whose pi exited is restarted, and
    /// a session is resumed. `Failed` tells why it can't be.
    pub fn open_row(&mut self, row: &Row, cx: &mut Context<Self>) {
        if self.opening.is_some() || !row.is_openable() || self.is_leaving(row) {
            return;
        }
        let agent = row.agent.as_ref().and_then(|agent| self.agents.get(&*agent.id));
        let (key, request) = match (agent, &row.session_file) {
            (Some(agent), _) if is_live(agent) => {
                let id = agent.id.clone();
                return self.select(id, cx);
            }
            (Some(agent), _) => (agent.id.clone(), self.api.restart_agent(&agent.id)),
            (None, Some(file)) => (file.to_string(), self.api.open_session(file)),
            // It was closed before it had a session.
            (None, None) => return,
        };
        let opened = self.open_with(Opening { key: Some(key), cwd: row.cwd.to_string() }, request, cx);
        self.tell_failure(opened, cx);
    }

    /// Starts a conversation in the folder. `Failed` tells why it can't.
    pub fn start_in(&mut self, cwd: &str, cx: &mut Context<Self>) {
        if let Ok(started) = self.start(cwd, cx) {
            self.tell_failure(started, cx);
        }
    }

    /// Starts a conversation in the folder, for a caller that tells of a failure itself. The error is why none
    /// can start at the moment.
    pub fn start(&mut self, cwd: &str, cx: &mut Context<Self>) -> Result<Pending<()>, &'static str> {
        if self.opening.is_some() {
            return Err("Another conversation is being opened.");
        }
        if self.is_being_removed(cwd) {
            return Err("This worktree is being removed.");
        }
        let request = self.api.open_agent(cwd);
        Ok(self.open_with(Opening { key: None, cwd: cwd.to_owned() }, request, cx))
    }

    /// Opens the latest conversation of the folder, or starts one in a folder without any. Nothing happens in
    /// the folder of the open conversation, nor in one that is gone, unless its latest still runs, nor while that
    /// one goes.
    pub fn open_folder(&mut self, cwd: &str, cx: &mut Context<Self>) {
        if self.open_agent().is_some_and(|agent| agent.cwd == cwd) {
            return;
        }
        let overview = self.overview();
        let Some(folder) = overview.folder(cwd) else { return };
        match folder.rows.first() {
            Some(row) => self.open_row(row, cx),
            None if folder.can_start_in() => self.start_in(cwd, cx),
            None => {}
        }
    }

    /// Whether the session of the conversation that was closed can be resumed.
    pub fn can_reopen(&self) -> bool {
        let Some(closed) = &self.closed else { return false };
        let session = closed.session_file.as_ref().and_then(|file| self.sessions.get(file));
        let is_there = session.is_some_and(|session| {
            !session.missing && !session.layout.as_ref().is_some_and(|layout| layout.missing)
        });
        // Its session goes with the worktree.
        is_there
            && !self.is_being_removed(&closed.cwd)
            && !self.is_ended(Some(&closed.agent), closed.session_file.as_deref())
    }

    /// Resumes the session of the conversation that was closed, with what was written there.
    pub fn reopen(&mut self, cx: &mut Context<Self>) {
        if self.opening.is_some() || !self.can_reopen() {
            return;
        }
        let Some(Closed { cwd, session_file: Some(file), .. }) = self.closed.clone() else { return };
        let request = self.api.open_session(&file);
        let opened = self.open_with(Opening { key: Some(file), cwd }, request, cx);
        self.tell_failure(opened, cx);
    }

    fn open_with(
        &mut self,
        opening: Opening,
        request: Pending<AgentInfo>,
        cx: &mut Context<Self>,
    ) -> Pending<()> {
        let is_new = opening.key.is_none();
        let resumes = |closed: &&Closed| opening.key.is_some() && opening.key == closed.session_file;
        self.reopening = self.closed.as_ref().filter(resumes).map(|closed| closed.agent.clone());
        self.opening = Some(opening);
        self.overview_changed(cx);
        cx.notify();
        let selections = self.selections;
        self.settle(request, cx, move |this, result, cx| {
            this.opening = None;
            if let (Some(closed), Ok(agent)) = (this.reopening.take(), result) {
                this.drafts.update(cx, |drafts, cx| drafts.hand_over(&closed, &agent.id, cx));
            }
            this.overview_changed(cx);
            cx.notify();
            this.show_opened(result, is_new, selections, cx);
        })
    }

    /// Shows the conversation that a request opened, unless the user went to another since there were this many
    /// `selections`.
    fn show_opened(
        &mut self,
        result: &Result<AgentInfo, ApiError>,
        is_new: bool,
        selections: u64,
        cx: &mut Context<Self>,
    ) {
        if let Ok(agent) = result
            && self.selections == selections
        {
            self.select(agent.id.clone(), cx);
            // Unless it is on its way out already.
            if is_new && self.is_open(&agent.id) {
                cx.emit(Started(agent.id.clone()));
            }
        }
    }

    fn tell_failure(&self, request: Pending<()>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            if let Err(error) = request.await {
                let _ = this.update(cx, |_, cx| cx.emit(Failed(error.to_string())));
            }
        })
        .detach();
    }

    // -----------------------------------------------------------------------
    // Closing and deleting

    /// Takes the conversation from the screen, as its agent is gone.
    pub(super) fn lose_conversation(&mut self) {
        let Some(conversation) = &self.conversation else { return };
        let agent = self.open_agent();
        let closed = Closed {
            agent: conversation.agent_id.clone(),
            title: agent.map_or_else(|| "New conversation".into(), |agent| self.title(agent)),
            cwd: agent.map(|agent| agent.cwd.clone()).unwrap_or_default(),
            session_file: agent.and_then(|agent| agent.session_file.clone()),
        };
        self.conversation = None;
        let is = |ending: &&mut Ending| ending.what.is(Some(&closed.agent), closed.session_file.as_deref());
        match self.endings.iter_mut().find(is) {
            Some(ending) => ending.closed = Some(closed),
            None => self.closed = Some(closed),
        }
    }

    /// What to delete to delete the conversation of this row, as it was drawn: its agent can have another session
    /// since. None when what it stood for can't be told any more.
    pub fn delete_target(&self, row: &Row) -> Option<DeleteTarget> {
        let agent = row.agent.as_ref().and_then(|agent| self.agents.get(&*agent.id));
        match (agent, &row.session_file) {
            (Some(agent), file) if agent.session_file.as_deref() == file.as_deref() => {
                Some(DeleteTarget::agent(agent))
            }
            (_, Some(file)) => Some(DeleteTarget::session(file)),
            (_, None) => None,
        }
    }

    /// Whether this client is closing or deleting the row's conversation.
    pub fn is_ending(&self, row: &Row) -> bool {
        self.is_ended(row.agent.as_ref().map(|agent| &*agent.id), row.session_file.as_deref())
    }

    fn is_ended(&self, agent: Option<&str>, file: Option<&str>) -> bool {
        self.endings.iter().any(|ending| ending.what.is(agent, file))
    }

    /// Whether the row's conversation is on its way out, by itself or with its worktree. It isn't opened then.
    pub fn is_leaving(&self, row: &Row) -> bool {
        self.is_ending(row) || self.is_being_removed(&row.cwd)
    }

    /// Whether what `open_folder` would open there is.
    pub fn is_latest_leaving(&self, cwd: &str) -> bool {
        let latest_is_ending = || {
            let overview = self.overview();
            overview.folder(cwd).and_then(|folder| folder.rows.first()).is_some_and(|row| self.is_ending(row))
        };
        self.is_being_removed(cwd) || latest_is_ending()
    }

    /// Whether nothing is being opened, closed, deleted or removed.
    #[cfg(test)]
    pub fn is_idle(&self) -> bool {
        let is_changing = self.sidebar.is_sending();
        self.opening.is_none() && self.endings.is_empty() && self.removing.is_none() && !is_changing
    }

    /// Moves the conversation's session to the Trash and stops its agent; one without a session is closed. On
    /// screen, it gives way to the start screen. Nothing happens when the target is gone or its deletion is
    /// already on its way. The request goes on if the answer is dropped.
    pub fn delete(&mut self, target: &DeleteTarget, cx: &mut Context<Self>) -> Pending<()> {
        let agent = target.agent.as_ref().and_then(|id| match self.open_agent() {
            Some(open) if open.id == *id => Some(open),
            _ => self.agents.get(id),
        });
        // Another session, such as one that the agent was moved to, isn't what the user was asked about.
        let is_same = |agent: &&AgentInfo| {
            target.session_id.is_none() || agent.session_id.is_none() || agent.session_id == target.session_id
        };
        let agent = agent.filter(is_same);
        // Asked about before pi said which session it has, the agent can be at any by then. It is closed, and the
        // session stays.
        let known = agent.filter(|_| target.session_id.is_some());
        let file = target.file.as_ref().or_else(|| known?.session_file.as_ref());
        let what = match (file, agent) {
            (Some(file), _) => Ended::Session(file.clone()),
            (None, Some(agent)) => Ended::Agent(agent.id.clone()),
            (None, None) => return Box::pin(async { Ok(()) }),
        };
        self.end(what, cx)
    }

    /// Stops the agent's pi. Its session stays. On screen, it gives way to the start screen.
    pub fn close(&mut self, agent: &str, cx: &mut Context<Self>) -> Pending<()> {
        self.end(Ended::Agent(agent.to_owned()), cx)
    }

    fn end(&mut self, what: Ended, cx: &mut Context<Self>) -> Pending<()> {
        if self.endings.iter().any(|ending| ending.what == what) {
            return Box::pin(async { Ok(()) });
        }
        let request = match &what {
            Ended::Agent(agent) => self.api.close_agent(agent),
            Ended::Session(file) => self.api.delete_session(file),
        };
        let id = self.next_ending;
        self.next_ending += 1;
        self.endings.push(Ending { id, what, closed: None });
        self.overview_changed(cx);
        let selections = self.selections;
        self.settle(request, cx, move |this, result, cx| {
            let Some(at) = this.endings.iter().position(|ending| ending.id == id) else { return };
            let Ending { what, closed, .. } = this.endings.remove(at);
            if result.is_ok() {
                let open = this.open_agent();
                let is_open = this.conversation.as_ref().is_some_and(|conversation| {
                    what.is(
                        Some(&conversation.agent_id),
                        open.and_then(|agent| agent.session_file.as_deref()),
                    )
                });
                if is_open {
                    this.conversation = None;
                }
            } else if this.conversation.is_none() && this.selections == selections {
                // It was stopped, but it is still there.
                this.closed = closed.or(this.closed.take());
            }
            this.tell_of_open(cx);
            this.overview_changed(cx);
            cx.notify();
        })
    }

    /// Awaits a request here, whoever drops the answer.
    fn settle<T: 'static>(
        &mut self,
        request: Pending<T>,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, &Result<T, ApiError>, &mut Context<Self>) + 'static,
    ) -> Pending<()> {
        let (sender, receiver) = async_channel::bounded(1);
        cx.spawn(async move |this, cx| {
            let result = request.await;
            let _ = this.update(cx, |this, cx| done(this, &result, cx));
            let _ = sender.send(result.map(drop)).await;
        })
        .detach();
        Box::pin(async move { receiver.recv().await.unwrap_or(Ok(())) })
    }

    // -----------------------------------------------------------------------
    // Worktrees

    /// The folder of the worktree that is being removed. None other is meanwhile.
    pub fn removing(&self) -> Option<&str> {
        self.removing.as_deref()
    }

    /// Whether the folder is in the worktree that is being removed. Nothing is opened or started there.
    pub fn is_being_removed(&self, folder: &str) -> bool {
        self.removing.as_ref().is_some_and(|path| is_inside(path, folder))
    }

    /// Removes the worktree at `path`, as `Api::remove_worktree` does. None while another one is being removed.
    /// The request goes on if the answer is dropped.
    pub fn remove_worktree(
        &mut self,
        path: &str,
        force: bool,
        cx: &mut Context<Self>,
    ) -> Option<Pending<()>> {
        if self.removing.is_some() {
            return None;
        }
        self.removing = Some(path.to_owned());
        self.overview_changed(cx);
        let request = self.api.remove_worktree(path, force);
        let path = path.to_owned();
        Some(self.settle(request, cx, move |this, result, cx| {
            this.removing = None;
            if result.is_ok() {
                // The stream can have yet to say so.
                if this.open_agent().is_some_and(|agent| is_inside(&path, &agent.cwd)) {
                    this.lose_conversation();
                    this.tell_of_open(cx);
                }
                if let Some(closed) = this.closed.as_mut().filter(|closed| is_inside(&path, &closed.cwd)) {
                    closed.session_file = None;
                }
            }
            this.overview_changed(cx);
            cx.notify();
        }))
    }

    /// Makes a worktree, as `Api::create_worktree` does, and shows the conversation that starts there, unless
    /// the user went to another meanwhile. The request goes on if the answer is dropped.
    pub fn create_worktree(
        &mut self,
        repo: &str,
        name: &str,
        branch: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Pending<()> {
        let request = self.api.create_worktree(repo, name, branch);
        let selections = self.selections;
        self.settle(request, cx, move |this, result, cx| this.show_opened(result, true, selections, cx))
    }
}
