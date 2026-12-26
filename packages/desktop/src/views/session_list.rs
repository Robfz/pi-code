//! Every conversation: those needing the user, the other running agents, then the past ones, with
//! search. Opening one selects its agent, restarts it when its pi exited, or resumes its session.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::list::{List, ListDelegate, ListItem, ListState};
use gpui_kit::component::{ActiveTheme as _, IconName, IndexPath, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::overview::{Listed, Overview, Row, RowAgent, Status};

use super::clock::now_ms;
use super::conversation_row::{meta_line, status_mark};
use super::error_text;
use super::session_dialogs::confirm_close;
use crate::format::relative_time;
use crate::session_actions::SessionActions;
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
            sections: Default::default(),
            current: None,
            query: String::new(),
            found: HashSet::new(),
            search_error: None,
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
    let highlighted = list.selected_index().and_then(|ix| Some(list.delegate().row(ix)?.row.key.clone()));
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
    /// The rows shown: those that need the user, the other running ones, and the past ones.
    sections: [Vec<Listed>; 3],
    /// The open conversation's agent.
    current: Option<SharedString>,
    /// Lowercase; empty when not searching.
    query: String,
    /// The session files the server found for `query`, or for the previous one until it answers.
    found: HashSet<String>,
    search_error: Option<SharedString>,
}

/// The other conversations, the latest first, each with its group's label.
fn past(overview: &Overview) -> Vec<Listed> {
    let rows = overview.groups.iter().flat_map(|group| {
        let needs_you = |row: &Row| matches!(row.status, Status::Input | Status::Failed);
        let past = group.rows().filter(move |row| !row.is_live() && !needs_you(row));
        past.map(|row| Listed { row: row.clone(), folder: group.label.clone() })
    });
    let mut rows: Vec<_> = rows.collect();
    rows.sort_by_key(|listed| Reverse(listed.row.recency));
    rows
}

impl Rows {
    fn section(&self, section: usize) -> (&'static str, &[Listed]) {
        (["Needs you", "Active", "Past"][section], &self.sections[section])
    }

    fn row(&self, ix: IndexPath) -> Option<&Listed> {
        self.section(ix.section).1.get(ix.row)
    }

    fn position(&self, key: &str) -> Option<IndexPath> {
        (0..3).find_map(|section| {
            let row = self.section(section).1.iter().position(|listed| &*listed.row.key == key)?;
            Some(IndexPath::new(row).section(section))
        })
    }

    fn rebuild(&mut self, cx: &App) {
        let overview = self.store.read(cx).overview();
        self.sections = [overview.needs_you.clone(), overview.active.clone(), past(&overview)];
        if !self.query.is_empty() {
            // The server searches the folders and names of listed sessions. A title can also be a first
            // message, and a new conversation isn't listed yet.
            let is_match = |Listed { row, folder }: &Listed| {
                row.session_file.as_ref().is_some_and(|file| self.found.contains(&**file))
                    || row.title.to_lowercase().contains(&self.query)
                    || row.meta(Some(folder)).rest.to_lowercase().contains(&self.query)
            };
            for rows in &mut self.sections {
                rows.retain(is_match);
            }
        }
    }

    fn render_close(&self, row: &Row, agent: &RowAgent, cx: &Context<ListState<Self>>) -> impl IntoElement {
        let (id, streaming, title) = (agent.id.to_string(), agent.streaming, row.title.clone());
        Button::new(SharedString::from(format!("close:{id}")))
            .ghost()
            .xsmall()
            .icon(IconName::Close)
            .accessibility_label(format!("Close {title}"))
            .tooltip("Close")
            .tab_stop(false)
            .loading(self.store.read(cx).is_ending(row))
            .on_click(cx.listener(move |list, _, window, cx| {
                cx.stop_propagation();
                let actions = SessionActions { store: list.delegate().store.clone(), agent_id: id.clone() };
                let store = actions.store.clone();
                confirm_close(&store, &id, streaming, &title, window, cx, move |window, cx| {
                    actions.close(window, cx).detach();
                });
            }))
    }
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
        let Listed { row, folder } = self.row(ix)?;
        let place = row.meta(Some(folder)).rest;
        Some(format!("{}, {place}, {}", row.title, row.status.label()).into())
    }

    fn is_item_disabled(&self, ix: IndexPath, _: &App) -> bool {
        self.row(ix).is_none_or(|listed| !listed.row.is_openable())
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
        let Listed { row, folder } = self.row(ix)?;
        let theme = cx.theme();
        let current = self.current.as_deref() == Some(&*row.key);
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
        let place = meta_line(row.meta(Some(folder)), row.status, cx).flex_1();
        let item =
            h_flex().items_start().gap_2().child(div().pt_0p5().child(status_mark(row.status, cx))).child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(SharedString::from(row.title.clone())),
                    )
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
            ListItem::new(SharedString::from(row.key.clone()))
                .group(ROW)
                .disabled(!row.is_openable())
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
            let row = list.selected_index().and_then(|ix| Some(list.delegate().row(ix)?.row.clone()));
            // The open conversation has its own tint.
            list.set_selected_index(None, window, cx);
            if let Some(row) = row {
                list.delegate().store.clone().update(cx, |store, cx| store.open_row(&row, cx));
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
