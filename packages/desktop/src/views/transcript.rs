//! The open conversation's rows, each kind in its own module.

mod answer;
mod entries;
mod files;
mod footer;
mod group;
mod live_status;
mod part;
mod stop;
mod thinking;
mod tool;
mod user_message;
mod worked;

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::*;
use pi_code_client::turns::{Step, StepKind, entry_view};

use super::clock::next_dot;
use super::column;
use super::look::LEAD;
use super::markdown::{MarkdownView, References};
use super::step_line::StepLine;
use crate::preferences::DiffFontChanged;
use crate::rows::{Row, RowKind};
use crate::store::Store;
use crate::tools::{self, Body, NamedText};

/// `TextView` parses a longer text in the background, and is empty meanwhile: in bytes.
const LONG: usize = 4096;
/// Long texts are parsed this many rows ahead of the viewport.
const AHEAD: usize = 40;

pub struct Transcript {
    store: Entity<Store>,
    /// Draws the rows again when a second has passed, while one in sight counts them.
    tick: Option<Task<()>>,
    /// The rows around the viewport whose long texts are held, with the version they had.
    prepared: HashMap<SharedString, u64>,
}

/// What a row is drawn with, besides what it says.
struct RowContext {
    key: SharedString,
    open: Option<bool>,
    store: Entity<Store>,
    body: Body,
    /// Whether the row shows something going on, and has to be drawn again as time passes.
    ticks: Cell<bool>,
}

impl RowContext {
    /// The row's step line, which opens what is under it when there is something.
    fn line(&self, line: StepLine) -> StepLine {
        let Some(is_open) = self.open else { return line };
        line.toggle(is_open, self.body.set_row_open(!is_open))
    }

    /// The line of something that goes on.
    fn working(&self, line: StepLine, cx: &App) -> StepLine {
        self.ticks.set(true);
        line.working(self.body.working_since(cx))
    }

    fn is_open(&self) -> bool {
        self.open == Some(true)
    }
}

impl Transcript {
    pub fn new(store: Entity<Store>, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        let preferences = store.read(cx).preferences.clone();
        cx.subscribe(&preferences, |this, _, _: &DiffFontChanged, cx| {
            if let Some(conversation) = &this.store.read(cx).conversation {
                conversation.list.remeasure();
            }
            cx.notify();
        })
        .detach();
        Self { store, tick: None, prepared: HashMap::new() }
    }

    fn row(&self, ix: usize, cx: &App) -> Option<Rc<Row>> {
        self.store.read(cx).conversation.as_ref()?.row(ix).cloned()
    }

    /// The Markdown that the row shows, by the key of its view.
    fn markdown(&self, row: &Row, cx: &App) -> Vec<NamedText> {
        let is_open = row.open == Some(true);
        let body = Body::new(row, self.store.clone());
        let named =
            |texts: Vec<NamedText>| texts.into_iter().map(|(name, text)| (body.id(&name), text)).collect();
        let step = match &row.kind {
            RowKind::Step(step) => step,
            RowKind::User { content, .. } => return named(user_message::markdown(content, &body, cx)),
            RowKind::Part { view, .. } => return named(view.markdown().into_iter().collect()),
            _ => return Vec::new(),
        };
        let texts = match &step.kind {
            StepKind::Text { text, .. } => return vec![(row.key.clone(), text.clone().into())],
            StepKind::Tool(_) => {
                let conversation = self.store.read(cx).conversation.as_ref();
                let Some(call) = conversation.and_then(|conversation| conversation.call(step)) else {
                    return Vec::new();
                };
                if !is_open {
                    return Vec::new();
                }
                tools::renderer(&call.name).markdown(&call, &body, cx)
            }
            StepKind::Entry(entry) => {
                entry_view(entry).map(|view| entries::markdown(view, is_open, &body, cx)).unwrap_or_default()
            }
            StepKind::Thinking(_) | StepKind::Stop(_) => return Vec::new(),
        };
        named(texts)
    }

    /// Holds the views of the long texts in the rows around the viewport that changed or came closer.
    fn prepare(&mut self, list: &ListState, window: &mut Window, cx: &mut Context<Self>) {
        let top = list.logical_scroll_top().item_ix;
        let mut prepared = HashMap::with_capacity(2 * AHEAD);
        for ix in top.saturating_sub(AHEAD)..(top + AHEAD).min(list.item_count()) {
            let Some(row) = self.row(ix, cx) else { continue };
            if self.prepared.get(&row.key) != Some(&row.version) {
                self.hold_views(ix, &row, window, cx);
            }
            prepared.insert(row.key.clone(), row.version);
        }
        self.prepared = prepared;
    }

    /// Holds the views of the long and streaming texts in the row, brought up to them.
    fn hold_views(&mut self, ix: usize, row: &Row, window: &mut Window, cx: &mut Context<Self>) {
        let (references, streams) = match &row.kind {
            RowKind::Step(Step { kind: StepKind::Text { streaming, .. }, .. }) => {
                (References::of_answers(&self.store, cx), *streaming)
            }
            _ => (References::Plain, false),
        };
        for (key, text) in self.markdown(row, cx) {
            let is_held = self.store.update(cx, |store, cx| {
                let held = store.conversation.as_mut().and_then(|conversation| conversation.view_mut(&key));
                held.map(|view| {
                    view.set_references(references.clone());
                    view.update(&text, streams, cx);
                })
                .is_some()
            });
            if is_held || text.len() <= LONG && !streams {
                continue;
            }
            let view = MarkdownView::new(&text, streams, references.clone(), window, cx);
            // A row out of sight is measured again too, once its text is parsed.
            cx.observe(view.state(), |_, _, cx| cx.notify()).detach();
            self.store.update(cx, |store, _| {
                if let Some(conversation) = &mut store.conversation {
                    conversation.hold_view(ix, key, view);
                }
            });
        }
    }

    /// Puts the row that the conversation pinned in its place. What is above it can be new, or never
    /// have been in sight, so it is laid out here for its height.
    fn place_pinned(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pin = self.store.update(cx, |store, _| {
            let conversation = store.conversation.as_mut()?;
            Some((conversation.take_pin()?, conversation.list.clone()))
        });
        let Some(((mut ix, mut above), list)) = pin else { return };
        let width = AvailableSpace::Definite(list.viewport_bounds().size.width);
        while above > px(0.) && ix > 0 {
            ix -= 1;
            let mut row = self.render_row(ix, window, cx);
            above -= row.layout_as_root(size(width, AvailableSpace::MinContent), window, cx).height;
        }
        list.scroll_to(ListOffset { item_ix: ix, offset_in_item: (-above).max(px(0.)) });
    }

    fn render_row(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        #[cfg(test)]
        super::renders::count(&super::renders::ROWS);
        let Some(row) = self.row(ix, cx) else { return div().into_any_element() };
        self.hold_views(ix, &row, window, cx);
        let context = RowContext {
            key: row.key.clone(),
            open: row.open,
            store: self.store.clone(),
            body: Body::new(&row, self.store.clone()),
            ticks: Cell::new(false),
        };
        let content = match &row.kind {
            RowKind::User { content, pending } => {
                user_message::render(&context, content, *pending, window, cx)
            }
            RowKind::MoreOfUser { message, text, is_last, pending } => {
                user_message::more(&context, message, text, *is_last, *pending, cx)
            }
            RowKind::Worked { duration_ms } => worked::render(&context, *duration_ms, cx),
            RowKind::Group(steps) => group::render(&context, steps, cx),
            RowKind::Step(step) => match &step.kind {
                StepKind::Text { text, .. } => answer::render(&context, text, cx),
                StepKind::Thinking(thinking) => thinking::render(&context, thinking, cx),
                StepKind::Tool(_) => tool::render(&context, step, window, cx),
                StepKind::Stop(stop) => stop::render(&context, stop, cx),
                StepKind::Entry(entry) => entry_view(entry)
                    .map(|view| entries::render(&context, view, window, cx))
                    .unwrap_or_else(|| div().into_any_element()),
            },
            RowKind::Part { view, is_first, is_last } => {
                part::render(&context, &**view, *is_first, *is_last, window, cx)
            }
            RowKind::Files(stats) => files::render(&context, stats, cx),
            RowKind::Footer { stats, shows_duration } => footer::render(&context, stats, *shows_duration, cx),
            RowKind::Bash { bash, running } => entries::bash(&context, bash, *running, cx),
            RowKind::LiveStatus => live_status::render(&context, cx),
            RowKind::RunError(error) => stop::error(&context, error, cx),
        };
        if context.ticks.get() && self.tick.is_none() {
            #[cfg(test)]
            super::renders::count(&super::renders::TICKS);
            self.tick = Some(next_dot(context.body.working_since(cx), cx));
        }
        column(if row.indented { div().pl(LEAD).child(content).into_any_element() } else { content })
            .pt(row.gap)
            .into_any_element()
    }
}

impl Render for Transcript {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        super::renders::count(&super::renders::TRANSCRIPT);
        // The rows drawn below ask for the next one.
        self.tick = None;
        self.place_pinned(window, cx);
        let this = cx.entity();
        let area = div().size_full().on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
            let delta = event.delta.pixel_delta(window.line_height()).y;
            this.store.update(cx, |store, _| {
                if let Some(conversation) = &mut store.conversation {
                    conversation.scrolled(delta);
                }
            });
        }));
        self.store.update(cx, |store, _| {
            if let Some(conversation) = &mut store.conversation {
                conversation.release_far_views();
                conversation.release_unused();
            }
        });
        let Some(conversation) = &self.store.read(cx).conversation else { return area };
        let list_state = conversation.list.clone();
        self.prepare(&list_state, window, cx);
        let rows = list(list_state.clone(), move |ix, window, cx| {
            this.update(cx, |this, cx| this.render_row(ix, window, cx))
        });
        // Where the row at the top starts to be read, in proportion to its height, stays when the width
        // changes with the window or the review pane. The end stays the end: the list follows it.
        let keep_place = canvas(
            {
                let list = list_state.clone();
                move |bounds, _, _| {
                    if list.viewport_bounds().size.width != bounds.size.width {
                        list.remeasure();
                    }
                }
            },
            |_, _, _, _| (),
        );
        area.vertical_scrollbar(&list_state).child(keep_place.absolute().size_full()).child(rows.size_full())
    }
}
