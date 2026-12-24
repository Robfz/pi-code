//! The window: live agents on the left, one conversation on the right.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::text::{TextView, TextViewState};
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::client::{Client, Update};
use pi_code_client::live::ToolStatus;
use pi_code_client::protocol::{AgentInfo, SessionSummary, StreamFrame};
use pi_code_client::session::Session;

use crate::rows::{self, Row, RowKind, ToolOutcome};

/// Updates are applied at most once per frame.
const FRAME: Duration = Duration::from_millis(16);

pub struct PiCode {
    client: Client,
    agents: HashMap<String, AgentInfo>,
    sessions: HashMap<String, SessionSummary>,
    branches: HashMap<String, String>,
    connected: bool,
    selected: Option<String>,
    /// The selected agent's conversation, once its snapshot landed.
    session: Option<Session>,
    /// A snapshot is in flight: the selected agent's events are superseded by it.
    refetching: bool,
    committed: Vec<Row>,
    /// The branch `committed` was built from.
    branch: Vec<String>,
    live: Vec<Row>,
    results: HashMap<String, ToolOutcome>,
    expanded: HashSet<SharedString>,
    /// Views of the blocks that streamed since the conversation was opened, by row key.
    streamed: HashMap<SharedString, Entity<TextViewState>>,
    list: ListState,
    sidebar_scroll: ScrollHandle,
}

impl PiCode {
    pub fn new(url: &str, agent: Option<String>, cx: &mut Context<Self>) -> Self {
        let (sender, updates) = async_channel::unbounded();
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            while let Ok(first) = updates.recv().await {
                let applied = this.update(cx, |this, cx| {
                    this.update_from(
                        std::iter::once(first).chain(std::iter::from_fn(|| updates.try_recv().ok())),
                        cx,
                    );
                });
                if applied.is_err() {
                    return;
                }
                cx.background_executor().timer(FRAME).await;
            }
        })
        .detach();

        let list = ListState::new(0, ListAlignment::Bottom, px(400.));
        list.set_follow_mode(FollowMode::Tail);
        let mut this = Self {
            client: Client::new(url, sender),
            agents: HashMap::new(),
            sessions: HashMap::new(),
            branches: HashMap::new(),
            connected: false,
            selected: None,
            session: None,
            refetching: false,
            committed: Vec::new(),
            branch: Vec::new(),
            live: Vec::new(),
            results: HashMap::new(),
            expanded: HashSet::new(),
            streamed: HashMap::new(),
            list,
            sidebar_scroll: ScrollHandle::new(),
        };
        this.client.connect(None);
        if let Some(id) = agent {
            this.select(id, cx);
        }
        this
    }

    fn select(&mut self, id: String, cx: &mut Context<Self>) {
        if self.selected.as_ref() == Some(&id) {
            return;
        }
        self.close();
        self.selected = Some(id);
        self.refetch();
        cx.notify();
    }

    fn close(&mut self) {
        self.selected = None;
        self.session = None;
        self.refetching = false;
        self.committed.clear();
        self.branch.clear();
        self.live.clear();
        self.results.clear();
        self.expanded.clear();
        self.streamed.clear();
        self.list.reset(0);
        self.list.set_follow_mode(FollowMode::Tail);
    }

    fn refetch(&mut self) {
        if let Some(id) = &self.selected {
            self.refetching = true;
            self.client.fetch_snapshot(id);
        }
    }

    fn set_sessions(&mut self, sessions: Vec<SessionSummary>) {
        self.sessions = sessions.into_iter().map(|s| (s.file.clone(), s)).collect();
    }

    fn update_from(&mut self, updates: impl Iterator<Item = Update>, cx: &mut Context<Self>) {
        let mut transcript_changed = false;
        for update in updates {
            match update {
                Update::Frame { generation, frame } if self.client.is_current_stream(generation) => {
                    self.connected = true;
                    transcript_changed |= self.apply_frame(*frame);
                }
                Update::Lost { generation } if self.client.is_current_stream(generation) => {
                    self.connected = false
                }
                Update::Snapshot { request, snapshot } if self.client.is_current_request(request) => {
                    if self.selected.as_ref() != Some(&snapshot.agent.id) {
                        continue;
                    }
                    self.refetching = false;
                    self.client.connect(Some((&snapshot.agent.id, snapshot.seq)));
                    self.session = Some(Session::from(*snapshot));
                    transcript_changed = true;
                }
                Update::Gone { request } if self.client.is_current_request(request) => self.close(),
                _ => {}
            }
        }
        if transcript_changed {
            self.sync_committed();
        }
        self.sync_live(cx);
        cx.notify();
    }

    /// Returns whether the selected conversation's transcript changed.
    fn apply_frame(&mut self, frame: StreamFrame) -> bool {
        match frame {
            StreamFrame::Baseline { agents, sessions, branches } => {
                self.agents = agents.into_iter().map(|a| (a.id.clone(), a)).collect();
                self.set_sessions(sessions);
                self.branches = branches;
                // Another `startedAt` means the agent was restarted, with a new event log.
                if let Some(session) = self.session.as_ref().filter(|_| !self.refetching) {
                    match self.agents.get(&session.agent.id) {
                        None => self.close(),
                        Some(agent) if agent.started_at != session.agent.started_at => self.refetch(),
                        Some(_) => {}
                    }
                }
            }
            StreamFrame::Event { agent_id, seq, event } => {
                if self.refetching || self.selected.as_ref() != Some(&agent_id) {
                    return false;
                }
                let Some(session) = &mut self.session else { return false };
                let applied = session.apply(seq, event);
                if applied.became_ready {
                    self.refetch();
                }
                return applied.transcript;
            }
            StreamFrame::Resync { agent_id } => {
                if self.selected.as_ref() == Some(&agent_id) && !self.refetching {
                    self.refetch();
                }
            }
            StreamFrame::Agent { agent } => {
                self.agents.insert(agent.id.clone(), agent);
            }
            StreamFrame::AgentClosed { agent_id } => {
                self.agents.remove(&agent_id);
                if self.selected.as_ref() == Some(&agent_id) {
                    self.close();
                }
            }
            StreamFrame::Catalog { sessions } => self.set_sessions(sessions),
            StreamFrame::Branch { cwd, branch: Some(branch) } => {
                self.branches.insert(cwd, branch);
            }
            StreamFrame::Branch { cwd, branch: None } => {
                self.branches.remove(&cwd);
            }
            StreamFrame::Unknown => {}
        }
        false
    }

    /// Brings the committed rows up to the active branch: appends when it grew, else rebuilds.
    fn sync_committed(&mut self) {
        let Some(session) = &self.session else { return };
        let branch = session.active_branch();
        let grew = !self.branch.is_empty()
            && branch.len() >= self.branch.len()
            && self.branch.iter().zip(&branch).all(|(id, entry)| *id == entry.id);
        let old_len = self.committed.len();
        if !grew {
            self.branch.clear();
            self.committed.clear();
            self.results.clear();
        }
        let first = self.branch.len();
        let mut answered = Vec::new();
        for entry in &branch[first..] {
            let known = self.results.len();
            rows::push_entry(entry, &mut self.committed, &mut self.results);
            if self.results.len() != known
                && let pi_code_client::protocol::EntryBody::Message {
                    message: pi_code_client::protocol::Message::ToolResult { tool_call_id, .. },
                } = &entry.body
            {
                answered.push(tool_call_id.as_str());
            }
            self.branch.push(entry.id.clone());
        }
        if !grew {
            self.live.clear();
            self.list.reset(self.committed.len());
            return;
        }
        // Rows that streamed keep their place (and measured height) when they are committed.
        let added = &self.committed[old_len..];
        let kept = added.iter().zip(&self.live).take_while(|(a, b)| a.key == b.key).count();
        self.live.drain(..kept);
        self.list.remeasure_items(old_len..old_len + kept);
        self.list.splice(old_len + kept..old_len + kept, added.len() - kept);
        for (ix, row) in self.committed[..old_len].iter().enumerate() {
            if answered.contains(&row.key.as_ref()) {
                self.list.remeasure_items(ix..ix + 1);
            }
        }
    }

    /// Rebuilds the live rows and tells the list which of them changed.
    fn sync_live(&mut self, cx: &mut Context<Self>) {
        let next = self.session.as_ref().map(|s| rows::live_rows(&s.live)).unwrap_or_default();
        let base = self.committed.len();
        let same = next.iter().zip(&self.live).take_while(|(a, b)| a.key == b.key).count();
        for (ix, (row, old)) in next.iter().zip(&self.live).take(same).enumerate() {
            if row.version() != old.version() {
                self.list.remeasure_items(base + ix..base + ix + 1);
            }
        }
        if same < self.live.len() || same < next.len() {
            self.list.splice(base + same..base + self.live.len(), next.len() - same);
        }
        for row in &next {
            if let RowKind::Text { text } = &row.kind {
                match self.streamed.get(&row.key) {
                    Some(view) => view.update(cx, |view, cx| view.set_text(text, cx)),
                    None => {
                        let view = cx.new(|cx| TextViewState::markdown(text, cx));
                        self.streamed.insert(row.key.clone(), view);
                    }
                }
            }
        }
        self.live = next;
        // An expanded tool's output grows while it runs.
        let Some(session) = &self.session else { return };
        if !session.live.tools.is_empty() {
            for (ix, row) in self.committed.iter().enumerate() {
                if self.expanded.contains(&row.key) && session.live.tools.contains_key(row.key.as_ref()) {
                    self.list.remeasure_items(ix..ix + 1);
                }
            }
        }
    }

    fn toggle(&mut self, ix: usize, key: SharedString, cx: &mut Context<Self>) {
        if !self.expanded.remove(&key) {
            self.expanded.insert(key);
        }
        self.list.remeasure_items(ix..ix + 1);
        cx.notify();
    }

    fn title(&self, agent: &AgentInfo) -> SharedString {
        let session = agent.session_file.as_ref().and_then(|file| self.sessions.get(file));
        agent
            .session_name
            .clone()
            .or_else(|| session.and_then(|s| s.name.clone().or_else(|| s.first_message.clone())))
            .map(|title| title.lines().next().unwrap_or_default().to_owned())
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| "New conversation".into())
            .into()
    }

    // -----------------------------------------------------------------------
    // Rendering

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let last_prompt = |agent: &AgentInfo| {
            let session = agent.session_file.as_ref().and_then(|file| self.sessions.get(file));
            session.and_then(|s| s.last_prompt_at.clone())
        };
        let mut agents: Vec<&AgentInfo> = self.agents.values().collect();
        agents.sort_by_cached_key(|agent| (Reverse(last_prompt(agent)), agent.id.clone()));
        let theme = cx.theme();
        let (hover, active, muted) = (theme.sidebar_accent, theme.sidebar_accent, theme.muted_foreground);
        let items: Vec<AnyElement> = agents
            .into_iter()
            .map(|agent| {
                let theme = cx.theme();
                let dot = match (agent.is_streaming, agent.attention.as_str()) {
                    (_, "input") => theme.warning,
                    (_, "failed") => theme.danger,
                    (true, _) => theme.info,
                    (_, "finished") => theme.success,
                    _ => theme.border,
                };
                let folder = folder(&agent.cwd);
                let place = match self.branches.get(&agent.cwd) {
                    Some(branch) => format!("{folder} · {branch}"),
                    None => folder,
                };
                let id = agent.id.clone();
                h_flex()
                    .id(SharedString::from(agent.id.clone()))
                    .gap_2()
                    .px_3()
                    .py_1p5()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .when(self.selected.as_ref() == Some(&agent.id), |el| el.bg(active))
                    .child(div().size_2().flex_none().rounded_full().bg(dot))
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(div().text_sm().truncate().child(self.title(agent)))
                            .child(div().text_xs().text_color(muted).truncate().child(place)),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.select(id.clone(), cx)))
                    .into_any_element()
            })
            .collect();
        let theme = cx.theme();
        v_flex()
            .w(px(280.))
            .h_full()
            .flex_none()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.border)
            .child(
                div()
                    .id("agents")
                    .size_full()
                    .p_2()
                    .pt_8()
                    .overflow_y_scroll()
                    .track_scroll(&self.sidebar_scroll)
                    .children(items),
            )
    }

    fn render_header(&self, session: &Session, cx: &App) -> impl IntoElement {
        let model = session.state.as_ref().and_then(|s| s.model.as_ref());
        let thinking = session.state.as_ref().and_then(|s| s.thinking_level.clone());
        let details = [
            Some(folder(&session.agent.cwd)),
            model.map(|m| m.name.clone().unwrap_or_else(|| m.id.clone())),
            thinking.map(|level| format!("thinking {level}")),
        ];
        v_flex()
            .flex_none()
            .px_6()
            .py_3()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(self.title(&session.agent)))
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(details.into_iter().flatten().collect::<Vec<_>>().join(" · ")),
            )
    }

    fn render_status(&self, session: Option<&Session>, cx: &App) -> impl IntoElement {
        let theme = cx.theme();
        let mut color = theme.muted_foreground;
        let mut text = String::from("Read-only");
        if let Some(session) = session {
            let run = &session.live.run;
            if let Some(dialog) = session.live.dialogs.first() {
                let title = dialog.request.get("title").and_then(|t| t.as_str()).unwrap_or("a question");
                color = theme.warning;
                text = format!("Waiting for an answer in the web client: {title}");
            } else if let Some(retry) = &run.retry {
                color = theme.warning;
                text = format!("Retry {}/{}: {}", retry.attempt, retry.max_attempts, retry.error_message);
            } else if run.compaction.is_some() {
                text = "Compacting…".into();
            } else if run.active {
                color = theme.info;
                let queued = session.live.queue.steering.len() + session.live.queue.follow_up.len();
                text = if queued > 0 { format!("Working… {queued} queued") } else { "Working…".into() };
            } else if let Some(error) = &run.last_error {
                color = theme.danger;
                text.clone_from(error);
            }
        }
        if !self.connected {
            color = theme.warning;
            text = "Connecting…".into();
        }
        div()
            .flex_none()
            .px_6()
            .py_2()
            .border_t_1()
            .border_color(theme.border)
            .text_xs()
            .text_color(color)
            .truncate()
            .child(text)
    }

    fn render_row(&self, ix: usize, this: &Entity<Self>, cx: &App) -> AnyElement {
        let row = match self.committed.get(ix) {
            Some(row) => row,
            None => match self.live.get(ix - self.committed.len()) {
                Some(row) => row,
                None => return div().into_any_element(),
            },
        };
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let markdown = |text: &SharedString| match self.streamed.get(&row.key) {
            Some(view) => TextView::new(view),
            None => TextView::markdown(row.key.clone(), text.clone()),
        };
        let toggle = {
            let (this, key) = (this.clone(), row.key.clone());
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                let key = key.clone();
                this.update(cx, |this, cx| this.toggle(ix, key, cx));
            }
        };
        let expanded = self.expanded.contains(&row.key);
        let arrow = if expanded { "▾" } else { "▸" };
        let summary_line = || {
            h_flex()
                .id(SharedString::from(format!("{}:toggle", row.key)))
                .gap_2()
                .text_sm()
                .cursor_pointer()
                .child(div().flex_none().text_color(muted).child(arrow))
        };
        let body = match &row.kind {
            RowKind::User { text, images } => v_flex()
                .p_3()
                .rounded_lg()
                .bg(theme.secondary)
                .child(text.clone())
                .when(*images > 0, |el| {
                    el.child(div().text_xs().text_color(muted).child(format!("{images} image(s), not shown")))
                })
                .into_any_element(),
            RowKind::Text { text } => markdown(text).into_any_element(),
            RowKind::Thinking { text, live } => v_flex()
                .gap_1()
                .text_color(muted)
                .child(summary_line().on_click(toggle).child(if *live { "Thinking…" } else { "Thought" }))
                .when(expanded, |el| el.child(div().pl_5().text_sm().child(text.clone())))
                .into_any_element(),
            RowKind::Tool { name, summary, args } => {
                let live = self.session.as_ref().and_then(|s| rows::live_outcome(&s.live, &row.key));
                let outcome = self.results.get(row.key.as_ref()).cloned().or(live);
                let (label, color) = match outcome.as_ref().map(|o| o.status) {
                    Some(ToolStatus::Running) => ("running", theme.info),
                    Some(ToolStatus::Done) => ("", muted),
                    Some(ToolStatus::Error) => ("failed", theme.danger),
                    None => ("", muted),
                };
                let duration = outcome.as_ref().and_then(|o| o.duration_ms).filter(|ms| *ms >= 1000.);
                v_flex()
                    .gap_1()
                    .child(
                        summary_line()
                            .on_click(toggle)
                            .child(div().flex_none().font_weight(FontWeight::MEDIUM).child(name.clone()))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_color(muted)
                                    .child(summary.clone()),
                            )
                            .child(div().flex_none().text_color(color).child(label))
                            .children(duration.map(|ms| {
                                div()
                                    .flex_none()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(format!("{:.1}s", ms / 1000.))
                            })),
                    )
                    .when(expanded, |el| {
                        let patch = outcome.as_ref().and_then(|o| o.patch.clone());
                        let input = match &patch {
                            Some(patch) => fence("diff", patch),
                            None => fence("json", args),
                        };
                        let output = outcome.as_ref().map(|o| o.output.clone()).filter(|o| !o.is_empty());
                        let images = outcome.as_ref().map_or(0, |o| o.images);
                        el.child(TextView::markdown(SharedString::from(format!("{}:in", row.key)), input))
                            .children(output.map(|output| {
                                TextView::markdown(
                                    SharedString::from(format!("{}:out", row.key)),
                                    fence("", &output),
                                )
                            }))
                            .when(images > 0, |el| {
                                el.child(
                                    div()
                                        .text_xs()
                                        .text_color(muted)
                                        .child(format!("{images} image(s), not shown")),
                                )
                            })
                    })
                    .into_any_element()
            }
            RowKind::Bash { command, output, failed } => v_flex()
                .gap_1()
                .child(
                    div()
                        .text_sm()
                        .font_family(theme.mono_font_family.clone())
                        .when(*failed, |el| el.text_color(theme.danger))
                        .child(format!("$ {command}")),
                )
                .child(TextView::markdown(row.key.clone(), fence("", output)))
                .into_any_element(),
            RowKind::Error { text } => {
                div().text_sm().text_color(theme.danger).child(text.clone()).into_any_element()
            }
            RowKind::Note { text } => {
                div().text_xs().text_color(muted).child(text.clone()).into_any_element()
            }
        };
        h_flex()
            .w_full()
            .justify_center()
            .px_6()
            .py_1p5()
            .child(div().w_full().max_w(px(820.)).min_w_0().child(body))
            .into_any_element()
    }
}

/// The last two segments of a path.
fn folder(cwd: &str) -> String {
    let segments: Vec<&str> = cwd.rsplit('/').filter(|s| !s.is_empty()).take(2).collect();
    segments.into_iter().rev().collect::<Vec<_>>().join("/")
}

/// A fenced code block whose fence is longer than any run of backticks in `text`.
fn fence(language: &str, text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let ticks = "`".repeat(longest.max(2) + 1);
    format!("{ticks}{language}\n{text}\n{ticks}")
}

impl Render for PiCode {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        let main = v_flex().flex_1().min_w_0().h_full();
        let main = match &self.session {
            Some(session) => main.child(self.render_header(session, cx)).child(
                div().flex_1().min_h_0().vertical_scrollbar(&self.list).child(
                    list(self.list.clone(), move |ix, _, cx| this.read(cx).render_row(ix, &this, cx))
                        .size_full(),
                ),
            ),
            None => {
                let hint = if self.selected.is_some() { "Loading…" } else { "Select a conversation" };
                main.child(
                    h_flex().flex_1().justify_center().text_color(cx.theme().muted_foreground).child(hint),
                )
            }
        };
        h_flex()
            .size_full()
            .items_start()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.render_sidebar(cx))
            .child(main.child(self.render_status(self.session.as_ref(), cx)))
    }
}
