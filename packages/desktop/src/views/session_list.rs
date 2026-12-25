//! Every conversation: those needing the user, the other running agents, then the past ones, with
//! search. Opening one selects its agent, restarts it when its pi exited, or resumes its session.

use std::collections::HashSet;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::list::{List, ListDelegate, ListItem, ListState};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, IndexPath, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::clock::now_ms;
use super::session_dialogs::confirm_close;
use super::{error_text, show_error, text_tone};
use crate::format::relative_time;
use crate::overview::{Overview, Row, RowAgent, Status};
use crate::store::{Connection, OverviewChanged, Store};

const SEARCH_DEBOUNCE: Duration = Duration::from_millis(150);
/// How often the relative times are refreshed.
const TICK: Duration = Duration::from_secs(60);
/// The hover group of a row.
const ROW: &str = "row";

pub struct SessionList {
    list: Entity<ListState<Rows>>,
}

impl SessionList {
    pub fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let rows = Rows {
            store: store.clone(),
            overview: Overview::default(),
            current: None,
            query: String::new(),
            found: HashSet::new(),
            search_error: None,
            opening: None,
            closing: HashSet::new(),
        };
        let list = cx.new(|cx| ListState::new(rows, window, cx).searchable(true));
        cx.subscribe_in(&store, window, |this, _, _: &OverviewChanged, window, cx| {
            this.list.update(cx, |list, cx| {
                refresh(list, window, cx);
            });
        })
        .detach();
        // The store changes with every event of the open conversation, the list doesn't.
        cx.observe(&store, |this, store, cx| {
            let current = store.read(cx).conversation.as_ref().map(|c| SharedString::from(&c.agent_id));
            if this.list.read(cx).delegate().current != current {
                this.list.update(cx, |list, cx| {
                    list.delegate_mut().current = current;
                    cx.notify();
                });
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if this.update(cx, |this, cx| this.list.update(cx, |_, cx| cx.notify())).is_err() {
                    return;
                }
            }
        })
        .detach();
        Self { list }
    }

    pub fn focus_search(&self, window: &mut Window, cx: &mut App) {
        self.list.update(cx, |list, cx| list.focus(window, cx));
    }
}

impl Render for SessionList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let error = self.list.read(cx).delegate().search_error.clone();
        v_flex()
            .size_full()
            .min_h_0()
            // With the list's own placeholder: one set here marks the list as changed at every render.
            .child(div().flex_1().min_h_0().child(List::new(&self.list).p_2()))
            .children(error.map(|error| error_text(error, cx).px_4().py_2().text_xs()))
    }
}

/// Rebuilds the rows, keeping the highlight on its conversation. While searching, the first row has it
/// if no other does, so Enter opens a match.
fn refresh(list: &mut ListState<Rows>, window: &mut Window, cx: &mut Context<ListState<Rows>>) {
    let highlighted = list.selected_index().and_then(|ix| Some(list.delegate().row(ix)?.key.clone()));
    list.delegate_mut().rebuild(cx);
    let rows = list.delegate();
    let first = || (0..3).find(|section| !rows.query.is_empty() && !rows.section(*section).1.is_empty());
    let ix = highlighted
        .and_then(|key| rows.position(&key))
        .or_else(|| first().map(|section| IndexPath::default().section(section)));
    list.set_selected_index(ix, window, cx);
    cx.notify();
}

pub struct Rows {
    store: Entity<Store>,
    /// The rows shown.
    overview: Overview,
    /// The open conversation's agent.
    current: Option<SharedString>,
    /// Lowercase; empty when not searching.
    query: String,
    /// The session files the server found for `query`, or for the previous one until it answers.
    found: HashSet<String>,
    search_error: Option<SharedString>,
    /// The row being resumed or restarted. No other opens meanwhile.
    opening: Option<SharedString>,
    /// The agents being closed.
    closing: HashSet<String>,
}

impl Rows {
    fn section(&self, section: usize) -> (&'static str, &[Row]) {
        match section {
            0 => ("Needs you", &self.overview.needs_you),
            1 => ("Active", &self.overview.active),
            _ => ("Past", &self.overview.past),
        }
    }

    fn row(&self, ix: IndexPath) -> Option<&Row> {
        self.section(ix.section).1.get(ix.row)
    }

    fn position(&self, key: &str) -> Option<IndexPath> {
        (0..3).find_map(|section| {
            let row = self.section(section).1.iter().position(|row| row.key == key)?;
            Some(IndexPath::new(row).section(section))
        })
    }

    fn rebuild(&mut self, cx: &App) {
        let store = self.store.read(cx);
        self.overview = Overview::new(&store.agents, &store.sessions, &store.branches);
        if !self.query.is_empty() {
            // The server searches the folders and names of listed sessions. A title can also be a first
            // message, and a new conversation isn't listed yet.
            self.overview.retain(|row| {
                row.session_file.as_ref().is_some_and(|file| self.found.contains(file))
                    || row.title.to_lowercase().contains(&self.query)
                    || row.place.to_lowercase().contains(&self.query)
            });
        }
    }

    fn open(&mut self, row: Row, window: &mut Window, cx: &mut Context<ListState<Self>>) {
        if self.opening.is_some() || !row.openable {
            return;
        }
        let api = &self.store.read(cx).api;
        let request = match (row.agent, row.session_file) {
            (Some(agent), _) if agent.live => {
                self.store.update(cx, |store, cx| store.select(agent.id, cx));
                return;
            }
            (Some(agent), _) => api.restart_agent(&agent.id),
            (None, Some(file)) => api.open_session(&file),
            (None, None) => return,
        };
        self.opening = Some(row.key);
        cx.spawn_in(window, async move |list, cx| {
            let result = request.await;
            list.update_in(cx, |list, window, cx| {
                let rows = list.delegate_mut();
                rows.opening = None;
                match result {
                    Ok(agent) => rows.store.update(cx, |store, cx| store.select(agent.id, cx)),
                    Err(error) => show_error(error, window, cx),
                }
                cx.notify();
            })
        })
        .detach();
    }

    fn close(&mut self, agent: String, window: &mut Window, cx: &mut Context<ListState<Self>>) {
        if !self.closing.insert(agent.clone()) {
            return;
        }
        let request = self.store.read(cx).api.close_agent(&agent);
        cx.spawn_in(window, async move |list, cx| {
            let result = request.await;
            list.update_in(cx, |list, window, cx| {
                list.delegate_mut().closing.remove(&agent);
                if let Err(error) = result {
                    show_error(error, window, cx);
                }
                cx.notify();
            })
        })
        .detach();
        cx.notify();
    }

    fn render_close(&self, row: &Row, agent: &RowAgent, cx: &Context<ListState<Self>>) -> impl IntoElement {
        let (id, streaming, title) = (agent.id.clone(), agent.streaming, row.title.clone());
        Button::new(SharedString::from(format!("close:{id}")))
            .ghost()
            .xsmall()
            .icon(IconName::Close)
            .accessibility_label(format!("Close {title}"))
            .tooltip("Close")
            .tab_stop(false)
            .loading(self.closing.contains(&id))
            .on_click(cx.listener(move |list, _, window, cx| {
                cx.stop_propagation();
                let store = list.delegate().store.clone();
                let (list, agent) = (cx.entity(), id.clone());
                // Closing takes the list, which is in use here.
                window.defer(cx, {
                    let title = title.clone();
                    move |window, cx| {
                        confirm_close(
                            &store,
                            &agent.clone(),
                            streaming,
                            &title,
                            window,
                            cx,
                            move |window, cx| {
                                list.update(cx, |list, cx| {
                                    list.delegate_mut().close(agent.clone(), window, cx)
                                });
                            },
                        );
                    }
                });
            }))
    }
}

/// The web's status mark: a green check for Finished, a halo around the dots that call for a look,
/// a hollow ring at rest.
fn status_mark(status: Status, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let dot = |color: Hsla| div().size_2().rounded_full().bg(color);
    let halo = |color: Hsla| div().p(px(3.)).rounded_full().bg(color.opacity(0.25)).child(dot(color));
    let mark = match status {
        Status::Input => halo(theme.warning),
        Status::Working => halo(theme.info),
        Status::Failed => dot(theme.danger),
        Status::Finished => div().child(Icon::new(IconName::Check).xsmall().text_color(theme.success)),
        Status::Closed | Status::Idle => {
            div().size_2().rounded_full().border_1().border_color(theme.muted_foreground)
        }
    };
    h_flex().size_4().flex_none().justify_center().child(mark)
}

impl ListDelegate for Rows {
    type Item = ListItem;

    fn sections_count(&self, _: &App) -> usize {
        3
    }

    fn items_count(&self, section: usize, _: &App) -> usize {
        self.section(section).1.len()
    }

    fn item_accessibility_label(&self, ix: IndexPath, _: &App) -> Option<SharedString> {
        let row = self.row(ix)?;
        Some(format!("{}, {}, {}", row.title, row.place, row.status.label()).into())
    }

    fn is_item_disabled(&self, ix: IndexPath, _: &App) -> bool {
        self.row(ix).is_none_or(|row| !row.openable)
    }

    fn perform_search(
        &mut self,
        query: &str,
        window: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Task<()> {
        self.query = query.to_lowercase();
        self.search_error = None;
        if query.is_empty() {
            self.found.clear();
            self.rebuild(cx);
            // The list highlights the first match, which there isn't.
            cx.defer_in(window, |list, window, cx| list.set_selected_index(None, window, cx));
            return Task::ready(());
        }
        self.rebuild(cx);
        let (api, query) = (self.store.read(cx).api.clone(), query.to_owned());
        cx.spawn_in(window, async move |list, cx| {
            cx.background_executor().timer(SEARCH_DEBOUNCE).await;
            let result = api.search_sessions(&query).await;
            let _ = list.update_in(cx, |list, window, cx| {
                let rows = list.delegate_mut();
                match result {
                    Ok(sessions) => rows.found = sessions.into_iter().map(|session| session.file).collect(),
                    Err(error) => rows.search_error = Some(error.to_string().into()),
                }
                refresh(list, window, cx);
            });
        })
    }

    fn render_section_header(
        &mut self,
        section: usize,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<impl IntoElement> {
        Some(
            div()
                .pt_3()
                .pb_1()
                .pl_8()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.theme().muted_foreground)
                .child(self.section(section).0),
        )
    }

    fn render_item(
        &mut self,
        ix: IndexPath,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<ListItem> {
        let row = self.row(ix)?;
        let theme = cx.theme();
        let current = self.current.as_ref() == Some(&row.key);
        let status = if self.opening.as_ref() == Some(&row.key) { Status::Working } else { row.status };
        let lead = match status {
            Status::Input => Some(("Waiting for you", text_tone(theme.warning, cx))),
            Status::Failed => Some(("Failed", text_tone(theme.danger, cx))),
            _ => None,
        };
        let close = row.agent.as_ref().map(|agent| {
            // Takes the time's place on the current and the hovered row.
            div()
                .absolute()
                .right_0()
                .when(!current, |el| el.invisible().group_hover(ROW, |style| style.visible()))
                .child(self.render_close(row, agent, cx))
        });
        let time = div()
            .flex_none()
            .when(close.is_some() && current, |el| el.invisible())
            .when(close.is_some() && !current, |el| el.group_hover(ROW, |style| style.invisible()))
            .child(relative_time(row.recency.at, now_ms()));
        let place = h_flex()
            .flex_1()
            .min_w_0()
            .children(lead.map(|(text, color)| div().flex_none().text_color(color).child(text)))
            .when(lead.is_some(), |el| el.child(div().flex_none().child(" · ")))
            .child(div().min_w_0().truncate().child(row.place.clone()));
        let item = h_flex().items_start().gap_2().child(div().pt_0p5().child(status_mark(status, cx))).child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(row.title.clone()))
                .child(
                    h_flex()
                        .relative()
                        .h_5()
                        .gap_2()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(place)
                        .child(time)
                        .children(close),
                ),
        );
        Some(
            ListItem::new(row.key.clone())
                .group(ROW)
                .disabled(!row.openable)
                .px_2()
                .py_1p5()
                .rounded(theme.radius)
                .when(current, |el| el.bg(theme.sidebar_accent))
                .child(item),
        )
    }

    fn render_empty(&mut self, _: &mut Window, cx: &mut Context<ListState<Self>>) -> impl IntoElement {
        let text = match (self.store.read(cx).connection != Connection::Connecting, self.query.is_empty()) {
            (false, _) => "Loading…",
            (true, true) => "No conversations yet.",
            (true, false) => "No matches.",
        };
        div().p_4().text_sm().text_color(cx.theme().muted_foreground).child(text)
    }

    fn set_selected_index(&mut self, _: Option<IndexPath>, _: &mut Window, _: &mut Context<ListState<Self>>) {
    }

    fn confirm(&mut self, _: bool, window: &mut Window, cx: &mut Context<ListState<Self>>) {
        cx.defer_in(window, |list, window, cx| {
            let row = list.selected_index().and_then(|ix| list.delegate().row(ix)).cloned();
            // The open conversation has its own tint.
            list.set_selected_index(None, window, cx);
            if let Some(row) = row {
                list.delegate_mut().open(row, window, cx);
            }
            cx.notify();
        });
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<ListState<Self>>) {
        if !self.query.is_empty() {
            cx.defer_in(window, |list, window, cx| list.set_query("", window, cx));
        }
    }
}
