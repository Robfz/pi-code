//! A file of the conversation's folder, as it is on disk or in a commit, under a row with its name.
//!
//! A file on disk is read again whenever it may have changed and whenever lines of it are opened. What is
//! read stays in place then, with the lines marked (`moves.rs`), also when it can't be read. One in a commit is
//! always the same.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::*;
use pi_code_client::api::{ApiError, Etag, Revalidated};
use pi_code_client::paths::split_path;
use pi_code_client::protocol::FileContent;
use pi_code_client::refs::CodeRef;

use super::message;
use super::moves::Moves;
use crate::review::{OpenFile, Target};
use crate::store::Store;
use crate::tools::plural;
use crate::views::lines::{CodeFont, LineSelection, Lines, Side};
use crate::views::look::{Look, MICRO, MICRO_LINE};
use crate::views::review::references::add_reference;
use crate::views::review::states::{load_error, loading, not_a_repository, reload_error};
use crate::visible::visible;

const HEADER: Pixels = px(36.);
/// Under the last line.
const END: Pixels = px(24.);

enum State {
    Loading,
    Failed(ApiError),
    Binary,
    TooLarge,
    Empty,
    Text(Rc<Lines>),
}

/// What to put in its place at the next frame.
enum Pin {
    /// A line, this far below the top of the view.
    Line(usize, Pixels),
    /// Lines, in the middle of the view.
    Middle(Range<usize>),
}

pub struct Viewer {
    store: Entity<Store>,
    agent: String,
    /// As it was opened.
    asked: String,
    rev: Option<String>,
    /// From the conversation's folder, as the server has it.
    path: Option<String>,
    state: State,
    /// Why what is shown couldn't be read again, if the last time it couldn't.
    failure: Option<ApiError>,
    /// Stands for the file shown.
    etag: Option<Etag>,
    request: Option<Task<()>>,
    /// The lines last opened, and whether they are still to be shown, which waits for the file.
    target: Option<Target>,
    is_target_waiting: bool,
    /// The lines last opened or picked.
    marked: Option<LineSelection>,
    /// The lines of the file, as one row, and what is under them.
    list: ListState,
    /// The width and font that the lines were last laid out in.
    laid: Option<(Pixels, CodeFont)>,
    pinned: Option<Pin>,
}

impl Viewer {
    /// Reads the file.
    pub fn new(
        store: Entity<Store>,
        agent: String,
        file: OpenFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            store,
            agent,
            asked: file.path,
            rev: file.rev,
            path: None,
            state: State::Loading,
            failure: None,
            etag: None,
            request: None,
            target: file.target,
            is_target_waiting: file.target.is_some(),
            marked: None,
            list: ListState::new(2, ListAlignment::Top, px(0.)).measure_all(),
            laid: None,
            pinned: None,
        };
        this.read(window, cx);
        this
    }

    /// Whether it shows this file, whichever its lines.
    pub fn is_of(&self, file: &OpenFile) -> bool {
        (&self.asked, &self.rev) == (&file.path, &file.rev)
    }

    pub fn is_busy(&self) -> bool {
        self.request.is_some()
    }

    /// Shows these lines, unless they were the last ones opened. The file is read again before, as it may
    /// have been written just now.
    pub fn go_to(&mut self, target: Option<Target>, window: &mut Window, cx: &mut Context<Self>) {
        if self.target == target {
            return;
        }
        self.target = target;
        self.is_target_waiting = target.is_some();
        self.reload(window, cx);
        if self.request.is_none() {
            self.show_target(window, cx);
        }
    }

    /// Reads the file again, unless it can't be another one.
    pub fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.rev.is_none() || matches!(self.state, State::Failed(_)) {
            self.read(window, cx);
        }
    }

    fn read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let api = &self.store.read(cx).api;
        let request = api.file_content(&self.agent, &self.asked, self.rev.as_deref(), self.etag.as_ref());
        // One that is on its way is dropped with its task: it may have been answered before the change.
        self.request = Some(cx.spawn_in(window, async move |this, cx| {
            let result = request.await;
            let _ = this.update_in(cx, |this, window, cx| this.take_in(result, window, cx));
        }));
        cx.notify();
    }

    fn take_in(
        &mut self,
        result: Result<Revalidated<FileContent>, ApiError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.request = None;
        self.failure = None;
        cx.notify();
        let shows_file = !matches!(self.state, State::Loading | State::Failed(_));
        match result {
            Ok(Revalidated::Unchanged) => {}
            Ok(Revalidated::Changed { value, etag }) => {
                self.etag = etag;
                let state = match &value.content {
                    _ if value.binary => State::Binary,
                    _ if value.too_large => State::TooLarge,
                    Some(text) if !text.is_empty() => {
                        State::Text(Rc::new(Lines::code(text_of(text), 1, &value.path)))
                    }
                    _ => State::Empty,
                };
                self.path = Some(value.path);
                self.replace(state, window);
            }
            Err(error) if shows_file && !error.is_answer() => self.failure = Some(error),
            Err(error) => {
                self.etag = None;
                self.replace(State::Failed(error), window);
            }
        }
        self.show_target(window, cx);
    }

    /// Shows this in the place of what was. Of a text that changed, what is in sight stays in place, and what
    /// is marked stays marked.
    fn replace(&mut self, state: State, window: &Window) {
        let pinned = self.pinned.take().or_else(|| self.reading(window));
        let before = std::mem::replace(&mut self.state, state);
        self.list.reset(2);
        let (State::Text(before), State::Text(after)) = (&before, &self.state) else {
            self.marked = None;
            return;
        };
        let moves = Moves::new(before, after);
        self.pinned = pinned.map(|pin| match pin {
            Pin::Line(line, y) => Pin::Line(moves.line(line), y),
            Pin::Middle(lines) => Pin::Middle(moves.line(lines.start)..moves.line(lines.end - 1) + 1),
        });
        let number = |number: u32| moves.line(number as usize - 1) as u32 + 1;
        self.marked = self.marked.map(|marked| LineSelection {
            start: number(marked.start),
            end: number(marked.end).max(number(marked.start)),
            ..marked
        });
    }

    /// The line at the top and where it is, unless the file is at its start.
    fn reading(&self, window: &Window) -> Option<Pin> {
        let (State::Text(lines), Some((width, font))) = (&self.state, &self.laid) else { return None };
        let ListOffset { item_ix, offset_in_item } = self.list.logical_scroll_top();
        if item_ix > 0 || offset_in_item == px(0.) {
            return None;
        }
        let starting = |range| lines.starting_between(range, *width, font, window);
        let in_sight = offset_in_item..offset_in_item + self.list.viewport_bounds().size.height;
        // One line can fill the view.
        let first = starting(in_sight).first().copied();
        let (line, top) = first.or_else(|| starting(px(0.)..offset_in_item).last().copied())?;
        Some(Pin::Line(line, top - offset_in_item))
    }

    /// Marks the lines that were opened and brings them to the middle, once the file is there. Of lines past
    /// its end it says so, unless the file may be longer by now.
    fn show_target(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let count = match &self.state {
            State::Text(lines) => lines.len(),
            State::Empty => 0,
            _ => return,
        };
        let Some(target) = self.target.filter(|_| self.is_target_waiting) else { return };
        // They come from what anyone wrote.
        let start = target.start.min(target.end).max(1);
        let end = target.start.max(target.end).max(1);
        if end as usize > count && self.failure.is_some() {
            return;
        }
        self.is_target_waiting = false;
        cx.notify();
        if end as usize > count {
            self.marked = None;
            let lines = plural(count, "line", "lines");
            let text = visible(format!("{} has only {lines}", self.shown_path()));
            return window.push_notification(Notification::info(text), cx);
        }
        self.marked = Some(LineSelection { side: Side::New, start, end });
        self.pinned = Some(Pin::Middle(start as usize - 1..end as usize));
    }

    fn shown_path(&self) -> &str {
        self.path.as_ref().unwrap_or(&self.asked)
    }

    fn font(&self, cx: &App) -> CodeFont {
        CodeFont::new(self.store.read(cx).preferences.read(cx).diff_font_size(), cx)
    }

    /// Brings the list up to the size it is about to be drawn in, and puts what was pinned in its place.
    fn settle(&mut self, view: Size<Pixels>, window: &Window, cx: &App) {
        let laid = (view.width, self.font(cx));
        if self.laid.as_ref() != Some(&laid) {
            self.pinned = self.pinned.take().or_else(|| self.reading(window));
            self.list.remeasure_items(0..2);
            self.laid = Some(laid.clone());
        }
        let (State::Text(lines), Some(pin)) = (&self.state, self.pinned.take()) else { return };
        let top_of = |line| lines.top_of(line, laid.0, &laid.1, window);
        let top = match pin {
            Pin::Line(line, y) => top_of(line) - y,
            Pin::Middle(lines) => {
                let (top, bottom) = (top_of(lines.start), top_of(lines.end));
                // Of more than fit, the first are shown.
                top - ((view.height - (bottom - top)) / 2.).max(px(0.))
            }
        };
        self.list.scroll_to(ListOffset { item_ix: 0, offset_in_item: top.max(px(0.)) });
    }

    /// Refers to the lines picked, in this version of the file.
    fn pick(this: &WeakEntity<Self>, lines: LineSelection, window: &mut Window, cx: &mut App) {
        let picked = this.update(cx, |this, _| {
            this.marked = Some(lines);
            let LineSelection { start, end, .. } = lines;
            let reference = CodeRef { path: this.shown_path().to_owned(), start, end, rev: this.rev.clone() };
            (this.store.clone(), reference)
        });
        if let Ok((store, reference)) = picked {
            add_reference(&store, &reference, window, cx);
        }
    }

    fn render_header(&self, cx: &mut Context<Self>) -> Div {
        let look = Look::of(cx);
        let back = Button::new("back-to-search")
            .ghost()
            .small()
            .icon(IconName::ChevronLeft)
            .tooltip("Back to search")
            .on_click(cx.listener(|this, _, _, cx| {
                let review = this.store.read(cx).review.clone();
                review.update(cx, |review, cx| review.close_file(&this.agent, cx));
            }));
        let whole = visible(self.shown_path().to_owned());
        let (name, folder) = split_path(self.shown_path());
        let folder =
            if folder.is_empty() { String::new() } else { format!("{}/", folder.trim_end_matches('/')) };
        let path = look
            .mono(div())
            .id("file-path")
            .test_support()
            .role(Role::Heading)
            .aria_label(whole.clone())
            .flex()
            .flex_1()
            .min_w_0()
            .text_size(MICRO)
            .line_height(MICRO_LINE)
            .whitespace_nowrap()
            .child(div().min_w_0().truncate().text_color(look.muted).child(visible(folder)))
            .child(div().flex_none().max_w_full().truncate().child(visible(name.to_owned())))
            .tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx));
        let rev = self.rev.as_ref().map(|rev| {
            let rev = visible(rev.clone());
            let label: SharedString = format!("As committed in {rev}").into();
            look.mono(div())
                .id("file-rev")
                .test_support()
                .role(Role::Label)
                .aria_label(label.clone())
                .max_w(relative(0.4))
                .truncate()
                .px_1p5()
                .py_0p5()
                .rounded(px(6.))
                .bg(look.chip)
                .text_size(MICRO)
                .line_height(MICRO_LINE)
                .text_color(look.muted)
                .child(format!("@{rev}"))
                .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
        });
        h_flex().flex_none().h(HEADER).pl_1p5().pr_3().gap_1().child(back).child(path).children(rev)
    }

    fn render_lines(&self, lines: &Rc<Lines>, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let settle = {
            let this = this.clone();
            move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
                this.update(cx, |this, cx| this.settle(bounds.size, window, cx));
            }
        };
        let (lines, id) = (lines.clone(), SharedString::from(format!("file:{}", self.shown_path())));
        let row = move |ix: usize, _: &mut Window, cx: &mut App| {
            if ix > 0 {
                return div().h(END).into_any_element();
            }
            let (font, marked) = this.read_with(cx, |this, cx| (this.font(cx), this.marked));
            let weak = this.downgrade();
            let view = lines.view(id.clone()).font(font).marked(marked);
            let view = view.on_pick(move |lines, window, cx| Self::pick(&weak, lines, window, cx));
            div().w_full().text_color(Look::of(cx).subtle).child(view).into_any_element()
        };
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(canvas(settle, |_, _, _, _| ()).absolute().size_full())
            .child(list(self.list.clone(), row).size_full())
            .vertical_scrollbar(&self.list)
            .into_any_element()
    }

    fn render_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let text: SharedString = match &self.state {
            State::Loading => return loading(cx),
            State::Text(lines) => return self.render_lines(lines, cx),
            State::Failed(error) => match (error.code(), &self.rev) {
                // Only what is in a commit needs a repository.
                (Some("not_a_git_repo"), Some(_)) => return not_a_repository().into_any_element(),
                (Some("file_not_found"), None) => "This file no longer exists.".into(),
                (Some("file_not_found"), Some(rev)) => visible(format!("This file isn't in version {rev}.")),
                _ => {
                    let retry = cx.listener(|this, _, window, cx| this.reload(window, cx));
                    return load_error("the file", error, retry, cx);
                }
            },
            State::Binary => "Binary file, not shown.".into(),
            State::TooLarge => "This file is too large to show (over 1 MB).".into(),
            State::Empty => "This file is empty.".into(),
        };
        message(text, cx)
    }
}

/// The text without the break that ends its last line, and with every break the same.
fn text_of(content: &str) -> SharedString {
    if content.contains('\r') {
        return content.lines().collect::<Vec<_>>().join("\n").into();
    }
    content.strip_suffix('\n').unwrap_or(content).to_owned().into()
}

impl Render for Viewer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = self.render_body(cx);
        let failure = self.failure.as_ref().map(|error| {
            reload_error("the file", error, cx.listener(|this, _, window, cx| this.reload(window, cx)), cx)
        });
        v_flex()
            .size_full()
            .child(self.render_header(cx))
            .children(failure)
            .child(div().flex_1().min_h_0().w_full().child(body))
    }
}
