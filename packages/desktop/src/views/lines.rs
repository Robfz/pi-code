//! Lines of text of any number: code, output, a diff. Only those in sight are laid out and drawn, at the
//! height that all of them have, so a row of the transcript or a `ScrollBox` can hold thousands.
//!
//! `Lines` is the text and what is beside it, made once (`Body::keep`); `Lines::view` draws it. Where its
//! lines wrap is found for all of them when the width changes, from the widths of the characters, and
//! each row is then drawn as a line of its own: heights are right before anything is drawn.
//!
//! The text joins the window's selection as one participant whose points are offsets in the text, so what
//! is copied doesn't depend on what is in sight, and leaves out numbers and signs.
//!
//! Where a view has `on_pick`, lines are picked by their numbers (`lines/picking.rs`).

mod drawn;
mod picking;
#[cfg(test)]
pub mod testing;

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::{
    TextSelectionContentKey, TextSelectionCoverage, TextSelectionHandle, TextSelectionRegistration,
    TextSelectionRun,
};
use gpui_kit::component::h_flex;
use gpui_kit::component::highlighter::HighlightTheme;
use gpui_kit::*;

use self::drawn::{Expanded, LineText, expand};
use self::picking::{Area, OnPick, Picking};
pub use self::picking::{LineSelection, Side};
use super::look::{INSET, Look, MICRO};
use super::syntax::{self, Colors, Source};

/// What the rows a line wraps into are moved in by, past where its code starts: in characters.
const HANG: u32 = 2;
/// A row has no more than this, in bytes, which is more than any window shows of a text that wraps. One
/// character with marks without end never wraps, and would be shaped whole at every frame.
const MAX_ROW: usize = 4096;
/// A strip between lines, with the space around it.
const STRIP: Pixels = px(28.);
const BAR: Pixels = px(3.);
/// Between the edge and the numbers of a diff, beside the bar.
const DIFF_INSET: Pixels = px(12.);
/// The height of a line of code, by the size of its text.
const CODE_LINE: f32 = 1.6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Added,
    Removed,
}

/// What a diff says of a line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mark {
    /// Its numbers before and after the change.
    pub numbers: [Option<usize>; 2],
    pub change: Option<Change>,
    /// The part of it that changed, in bytes.
    pub emphasis: Option<Range<usize>>,
}

/// What is beside the lines.
enum Gutter {
    None,
    /// A sign before the first line.
    Prompt(&'static str),
    /// Their numbers, from this one on.
    Numbers(usize),
    Diff(Diff),
}

/// The lines of a diff.
#[derive(Default)]
pub struct Diff {
    /// One for each line.
    pub marks: Vec<Mark>,
    /// The first line of each hunk.
    pub hunks: Vec<usize>,
    /// What is said between lines, in order.
    pub strips: Vec<Strip>,
}

/// Something said between two lines, or after the last.
#[derive(Clone, Debug, PartialEq)]
pub struct Strip {
    /// The line it comes before.
    pub line: usize,
    pub label: SharedString,
    /// How many unchanged lines it stands for.
    pub hidden: usize,
}

/// The font of code in a size of its own, rather than that of the text around it.
#[derive(Clone, Debug, PartialEq)]
pub struct CodeFont {
    family: SharedString,
    size: Pixels,
}

impl CodeFont {
    pub fn new(size: Pixels, cx: &App) -> Self {
        Self { family: Look::of(cx).mono_font, size }
    }

    fn text_font(&self, window: &Window) -> TextFont {
        let line_height = window.pixel_snap(self.size * CODE_LINE);
        TextFont { font: font(self.family.clone()), size: self.size, line_height }
    }
}

pub struct Lines {
    text: SharedString,
    /// Where each line is in the text.
    lines: Vec<Range<usize>>,
    gutter: Gutter,
    language: Option<SharedString>,
    layout: RefCell<Option<Rc<Layout>>>,
    /// Where the first lines go, and how many: those of the text that this one goes on from.
    known: RefCell<Option<(usize, Rc<Layout>)>>,
    colors: Rc<RefCell<Colors>>,
    /// What the colours are for.
    colored: RefCell<Option<Colored>>,
    /// The lines picked last, which stay marked.
    picked: Cell<Option<LineSelection>>,
}

struct Colored {
    theme: Arc<HighlightTheme>,
    _task: Task<()>,
}

impl Lines {
    fn new(text: impl Into<SharedString>, gutter: Gutter) -> Self {
        let text: SharedString = text.into();
        Self {
            lines: split(&text, 0).collect(),
            text,
            gutter,
            language: None,
            layout: RefCell::default(),
            known: RefCell::default(),
            colors: Rc::default(),
            colored: RefCell::default(),
            picked: Cell::default(),
        }
    }

    pub fn plain(text: impl Into<SharedString>) -> Self {
        Self::new(text, Gutter::None)
    }

    /// The lines of a text that grows. Of those in `before`, what the text had last, only the last is read
    /// and laid out again.
    pub fn grown(before: Option<&Self>, text: impl Into<SharedString>) -> Self {
        let text: SharedString = text.into();
        let same = before.and_then(|before| {
            let start = before.lines.last()?.start;
            let is_same = text.as_bytes().get(..start) == Some(&before.text.as_bytes()[..start]);
            is_same.then_some((before, before.len() - 1, start))
        });
        let Some((before, count, start)) = same else { return Self::plain(text) };
        let mut lines = before.lines[..count].to_vec();
        lines.extend(split(&text, start));
        let known = before.layout.borrow().clone().map(|layout| (count, layout));
        Self { text, lines, known: RefCell::new(known), ..Self::plain("") }
    }

    /// Text after a sign, such as a command.
    pub fn prompted(sign: &'static str, text: impl Into<SharedString>) -> Self {
        Self::new(text, Gutter::Prompt(sign))
    }

    /// The lines of the file at `path` from the one numbered `first`.
    pub fn code(text: impl Into<SharedString>, first: usize, path: &str) -> Self {
        Self { language: syntax::language_of(path), ..Self::new(text, Gutter::Numbers(first)) }
    }

    /// A diff of the file at `path`. `text` has its lines without their signs.
    pub fn diff(text: impl Into<SharedString>, diff: Diff, path: &str) -> Self {
        let count = diff.marks.len();
        let mut lines = Self::new(text, Gutter::Diff(diff));
        // An empty text is a line, and a patch can have none.
        lines.lines.truncate(count);
        Self { language: syntax::language_of(path), ..lines }
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn text(&self) -> &SharedString {
        &self.text
    }

    /// The lines in the font and colour of the text around them. `id` is unique in the transcript.
    pub fn view(self: &Rc<Self>, id: SharedString) -> LinesView {
        LinesView { id, lines: self.clone(), font: None, on_pick: None, marked: None, strip_buttons: None }
    }

    /// The numbers of a line, before and after the change. A file has the latter only.
    pub fn numbers(&self, line: usize) -> [Option<u32>; 2] {
        let numbers = match &self.gutter {
            Gutter::None | Gutter::Prompt(_) => [None, None],
            Gutter::Numbers(first) => [None, Some(first + line)],
            Gutter::Diff(diff) => diff.marks[line].numbers,
        };
        numbers.map(|number| number.and_then(|number| number.try_into().ok()))
    }

    /// Goes on from `before`, whose lines are all in this one: those picked stay marked, and what had
    /// colours keeps them until these lines have their own, so that nothing flashes.
    pub fn go_on_from(&self, before: &Self) {
        self.picked.set(before.picked.get());
        let mut rest = 0..self.len();
        let mut lines = before.lines.iter().enumerate().filter_map(|(ix, range)| {
            let own = rest.find(|own| self.numbers(*own) == before.numbers(ix))?;
            Some((range, self.lines[own].start))
        });
        let mut line = lines.next();
        let mut colors = Colors::new();
        for (part, color) in before.colors.borrow().iter() {
            while line.as_ref().is_some_and(|(range, _)| range.end < part.end) {
                line = lines.next();
            }
            let Some((range, start)) = &line else { break };
            colors.push((start + part.start - range.start..start + part.end - range.start, *color));
        }
        self.colors.replace(colors);
    }

    /// The text of a line.
    pub fn line(&self, line: usize) -> &str {
        &self.text[self.lines[line].clone()]
    }

    /// How far below the top of its view a line starts, in this width and font, also of one never drawn.
    pub fn top_of(&self, line: usize, width: Pixels, font: &CodeFont, window: &Window) -> Pixels {
        let layout = self.layout(width, &font.text_font(window), window);
        let row = layout.rows.partition_point(|row| row.line < line);
        layout.rows.get(row).map_or(layout.height, |row| row.top)
    }

    /// The lines that start between two heights of the view, with where they do.
    pub fn starting_between(
        &self,
        range: Range<Pixels>,
        width: Pixels,
        font: &CodeFont,
        window: &Window,
    ) -> Vec<(usize, Pixels)> {
        let layout = self.layout(width, &font.text_font(window), window);
        let first = layout.rows.partition_point(|row| row.top < range.start);
        let rows = layout.rows[first..].iter().take_while(|row| row.top < range.end);
        rows.filter(|row| row.range.start == 0).map(|row| (row.line, row.top)).collect()
    }

    pub fn diff_marks(&self) -> Option<&Diff> {
        match &self.gutter {
            Gutter::Diff(diff) => Some(diff),
            _ => None,
        }
    }

    /// The lines as code to parse: a file whole, a diff by hunk and side.
    fn sources(&self) -> Vec<Source> {
        let line = |ix: usize| (&self.text[self.lines[ix].clone()], self.lines[ix].start);
        let Some(diff) = self.diff_marks() else {
            let mut source = Source::default();
            (0..self.len()).map(line).for_each(|(text, at)| source.push(text, Some(at)));
            return vec![source];
        };
        let ends = diff.hunks.iter().skip(1).copied().chain([self.len()]);
        let mut sources = Vec::new();
        for (start, end) in diff.hunks.iter().copied().zip(ends) {
            let (mut old, mut new) = (Source::default(), Source::default());
            for (ix, mark) in diff.marks.iter().enumerate().take(end).skip(start) {
                let (text, at) = line(ix);
                match mark.change {
                    None => {
                        old.push(text, None);
                        new.push(text, Some(at));
                    }
                    Some(Change::Removed) => old.push(text, Some(at)),
                    Some(Change::Added) => new.push(text, Some(at)),
                }
            }
            sources.extend([old, new]);
        }
        sources
    }

    /// Finds the colours of the lines, unless they are known in this theme, and draws `view` again with
    /// them.
    fn color(&self, view: EntityId, cx: &mut App) {
        let Some(language) = &self.language else { return };
        let theme = Look::syntax(cx);
        let is_known = |colored: &Colored| Arc::ptr_eq(&colored.theme, &theme);
        if self.colored.borrow().as_ref().is_some_and(is_known) {
            return;
        }
        let (language, sources) = (language.clone(), self.sources());
        let highlighted = cx.background_executor().spawn({
            let theme = theme.clone();
            async move { syntax::highlight(&language, &sources, &theme) }
        });
        let colors = self.colors.clone();
        let task = cx.spawn(async move |cx| {
            colors.replace(highlighted.await);
            cx.update(|cx| cx.notify(view));
        });
        self.colored.replace(Some(Colored { theme, _task: task }));
    }

    /// The colours within `range`.
    fn colors_in(&self, range: &Range<usize>, mut each: impl FnMut(Range<usize>, Hsla)) {
        let colors = self.colors.borrow();
        let first = colors.partition_point(|(part, _)| part.end <= range.start);
        for (part, color) in colors[first..].iter().take_while(|(part, _)| part.start < range.end) {
            each(part.start.max(range.start)..part.end.min(range.end), *color);
        }
    }

    /// Where the lines go in `width`.
    fn layout(&self, width: Pixels, font: &TextFont, window: &Window) -> Rc<Layout> {
        let key = (width, font.size, font.line_height);
        if let Some(layout) = self.layout.borrow().as_ref().filter(|layout| layout.key == key) {
            return layout.clone();
        }
        // The first lines go where they went in the same width and font.
        let known = self.known.take().filter(|(_, layout)| layout.key == key);
        let layout = Rc::new(Layout::new(self, key, known, font, window));
        self.layout.replace(Some(layout.clone()));
        layout
    }
}

/// Where the lines of the text are from `start` on, which one of them starts at.
fn split(text: &str, mut start: usize) -> impl Iterator<Item = Range<usize>> {
    text[start..].split('\n').map(move |line| {
        let line = start..start + line.len();
        start = line.end + 1;
        line
    })
}

/// How the text is set.
#[derive(Clone)]
struct TextFont {
    font: Font,
    size: Pixels,
    line_height: Pixels,
}

/// A row: a line, or a part of one that wraps.
#[derive(Clone, Debug)]
struct RowPlace {
    line: usize,
    /// Of the line as it is drawn.
    range: Range<usize>,
    /// In characters.
    indent: u32,
    top: Pixels,
    /// Whether the line has other rows.
    wraps: bool,
}

type LayoutKey = (Pixels, Pixels, Pixels);

/// Where everything goes, from the top left.
struct Layout {
    key: LayoutKey,
    rows: Vec<RowPlace>,
    /// Of the lines that wrap, those that aren't drawn as they are.
    expanded: HashMap<usize, Rc<Expanded>>,
    /// The strips shown, and where.
    strips: Vec<(usize, Pixels)>,
    height: Pixels,
    line_height: Pixels,
    /// The width of a digit.
    digit: Pixels,
    /// The right edges of the columns of numbers, by side. None for a side without any.
    number_ends: [Option<Pixels>; 2],
    /// Where the signs are.
    sign: Pixels,
    /// Where the text is between.
    text: Range<Pixels>,
}

impl Layout {
    /// `known` is where the first lines go, and how many.
    fn new(
        lines: &Lines,
        key: LayoutKey,
        known: Option<(usize, Rc<Self>)>,
        font: &TextFont,
        window: &Window,
    ) -> Self {
        let (width, _, line_height) = key;
        let text_system = window.text_system();
        let font_id = text_system.resolve_font(&font.font);
        let advance = |c| text_system.advance(font_id, font.size, c).map_or(font.size, |size| size.width);
        let digit = advance('0');
        let column = |last: usize| digit * (last.max(10).ilog10() + 1) as f32;
        let mut number_ends = [None, None];
        let (sign, text) = match &lines.gutter {
            Gutter::None => (px(0.), px(0.)..width),
            Gutter::Prompt(sign) => (px(0.), digit * (sign.chars().count() + 1) as f32..width),
            Gutter::Numbers(first) => {
                let end = INSET + column(first + lines.len() - 1);
                number_ends[1] = Some(end);
                (end, end + digit * 2.0..width - INSET)
            }
            Gutter::Diff(diff) => {
                let mut end = DIFF_INSET;
                for (side, number_end) in number_ends.iter_mut().enumerate() {
                    if let Some(last) = diff.marks.iter().rev().find_map(|mark| mark.numbers[side]) {
                        *number_end = Some(end + column(last));
                        end += column(last) + digit;
                    }
                }
                (end, end + digit * 2.0..width - INSET)
            }
        };

        let room = (text.end - text.start).max(digit);
        let widest = (' '..='~').map(advance).fold(px(0.), Pixels::max);
        let indent = match lines.gutter {
            Gutter::Numbers(_) | Gutter::Diff(_) => IndentAdjustment::ExtraColumns(HANG),
            Gutter::None | Gutter::Prompt(_) => IndentAdjustment::NoIndent,
        };
        let mut wrapper = text_system.line_wrapper(font.font.clone(), font.size);
        let mut strips = lines.diff_marks().map(|diff| diff.strips.iter()).into_iter().flatten().enumerate();
        let mut strips = std::iter::from_fn(|| strips.next().map(|(ix, strip)| (ix, strip.line))).peekable();
        let mut layout = Self {
            key,
            rows: Vec::with_capacity(lines.len()),
            expanded: HashMap::new(),
            strips: Vec::new(),
            height: px(0.),
            line_height,
            digit,
            number_ends,
            sign,
            text,
        };
        let mut first = 0;
        if let Some((count, known)) = known {
            let end = known.rows.partition_point(|row| row.line < count);
            layout.rows.extend_from_slice(&known.rows[..end]);
            layout.height = layout.rows.last().map_or(px(0.), |row| row.top + line_height);
            let expanded = known.expanded.iter().filter(|(line, _)| **line < count);
            layout.expanded.extend(expanded.map(|(line, expanded)| (*line, expanded.clone())));
            first = count;
        }
        for (line, range) in lines.lines.iter().enumerate().skip(first) {
            #[cfg(test)]
            crate::views::renders::count(&crate::views::renders::WRAPPED);
            while let Some((ix, _)) = strips.next_if(|(_, before)| *before == line) {
                layout.push_strip(ix);
            }
            let text = expand(&lines.text[range.clone()]);
            let (mut start, mut hang) = (0, 0);
            if !text.is_ascii() || widest * text.len() as f32 > room {
                for boundary in wrapper.wrap_line(&[LineFragment::text(&text)], room, indent) {
                    layout.push_rows(line, &text, start..boundary.ix, hang, true);
                    (start, hang) = (boundary.ix, boundary.next_indent);
                }
            }
            layout.push_rows(line, &text, start..text.len(), hang, start > 0);
            let wraps = layout.rows.last().is_some_and(|row| row.wraps);
            if wraps && matches!(text, Cow::Owned(_)) {
                layout.expanded.insert(line, Rc::new(Expanded::new(&lines.text[range.clone()])));
            }
        }
        strips.for_each(|(ix, _)| layout.push_strip(ix));
        layout
    }

    fn push_strip(&mut self, ix: usize) {
        self.strips.push((ix, self.height));
        self.height += STRIP;
    }

    /// Adds a row, or as many as it takes with `MAX_ROW`.
    fn push_rows(&mut self, line: usize, text: &str, range: Range<usize>, indent: u32, mut wraps: bool) {
        let mut start = range.start;
        while range.end - start > MAX_ROW {
            let end = text.floor_char_boundary(start + MAX_ROW);
            self.push_row(line, start..end, indent, true);
            (start, wraps) = (end, true);
        }
        self.push_row(line, start..range.end, indent, wraps);
    }

    fn push_row(&mut self, line: usize, range: Range<usize>, indent: u32, wraps: bool) {
        self.rows.push(RowPlace { line, range, indent, top: self.height, wraps });
        self.height += self.line_height;
    }

    /// The line that the row is of.
    fn line_text<'a>(&'a self, lines: &'a Lines, row: &RowPlace) -> LineText<'a> {
        let line = lines.line(row.line);
        match self.expanded.get(&row.line) {
            Some(expanded) => LineText::Long(expanded),
            None if row.wraps => LineText::Plain(line),
            None => LineText::Short(line),
        }
    }

    /// The rows that are between `top` and `bottom`, at least in part.
    fn rows_between(&self, top: Pixels, bottom: Pixels) -> Range<usize> {
        let first = self.rows.partition_point(|row| row.top + self.line_height <= top);
        let end = self.rows.partition_point(|row| row.top < bottom);
        first..end.max(first)
    }

    /// Where the text of the row starts.
    fn text_start(&self, row: &RowPlace) -> Pixels {
        self.text.start + self.digit * row.indent as f32
    }
}

/// What the last frame drew, to find the text under a point.
struct Drawn {
    lines: Rc<Lines>,
    layout: Rc<Layout>,
    /// The rows in sight, and their text laid out.
    rows: Vec<(usize, TextLayout)>,
}

impl Drawn {
    /// The end of the text.
    fn end(&self) -> usize {
        self.lines.text.len()
    }

    /// The place in the text closest to a point, from the top left.
    fn place_at(&self, point: Point<Pixels>) -> usize {
        // The ends of a word are given at the top of its row, which is also the bottom of the one before.
        let y = point.y + px(0.5);
        if y < px(0.) || self.rows.is_empty() {
            return 0;
        }
        if y >= self.layout.height {
            return self.end();
        }
        let ix = self.layout.rows.partition_point(|row| row.top <= y).saturating_sub(1);
        // Out of sight, the text isn't laid out: the row in sight that is closest stands in.
        let ix = self.rows.partition_point(|(row, _)| *row <= ix).saturating_sub(1);
        let (row, text) = &self.rows[ix];
        let row = &self.layout.rows[*row];
        let x = point.x - self.layout.text_start(row);
        let in_row =
            text.line_layouts().first().map_or(0, |line| line.unwrapped_layout.closest_index_for_x(x));
        let line = self.layout.line_text(&self.lines, row);
        self.lines.lines[row.line].start + line.to_source(row.range.start + in_row)
    }
}

/// What a view keeps from frame to frame: its part in the window's selection.
struct Selection {
    handle: TextSelectionHandle,
    drawn: Rc<RefCell<Option<Drawn>>>,
    // A drag changes the selection without a frame of its own.
    _refresh: Subscription,
}

impl Selection {
    fn new(window: &Window, cx: &mut Context<Self>) -> Self {
        let handle = TextSelectionHandle::new("", cx);
        let drawn: Rc<RefCell<Option<Drawn>>> = Rc::default();
        let resolve = drawn.clone();
        handle.resolve_content_key_with(
            move |point, _| {
                let place = resolve.borrow().as_ref()?.place_at(point);
                Some(TextSelectionContentKey::new(place as u64))
            },
            cx,
        );
        let this = cx.weak_entity();
        handle.copy_with(
            move |cx| {
                let Some(this) = this.upgrade() else { return String::new() };
                let this = this.read(cx);
                let drawn = this.drawn.borrow();
                let selected = drawn.as_ref().zip(this.range(cx));
                selected.map(|(drawn, range)| drawn.lines.text[range].to_owned()).unwrap_or_default()
            },
            cx,
        );
        let refresh = handle.refresh_window_on_change(window, cx);
        Self { handle, drawn, _refresh: refresh }
    }

    /// The part of the text that is selected.
    fn range(&self, cx: &App) -> Option<Range<usize>> {
        let end = self.drawn.borrow().as_ref()?.end();
        let selection = self.handle.snapshot(cx)?;
        let own = |endpoint: gpui_kit::base::TextSelectionEndpoint| {
            let key =
                endpoint.content_key().filter(|_| endpoint.entity_id() == Some(self.handle.entity_id()))?;
            // The text may have changed since.
            Some((key.value() as usize).min(end))
        };
        let (anchor, cursor) = (own(selection.anchor()), own(selection.cursor()));
        let range = match selection.coverage() {
            TextSelectionCoverage::Full => 0..end,
            TextSelectionCoverage::FromStart => 0..anchor.or(cursor)?,
            TextSelectionCoverage::ToEnd => anchor.or(cursor)?..end,
            TextSelectionCoverage::Bounded => {
                let (anchor, cursor) = (anchor?, cursor?);
                anchor.min(cursor)..anchor.max(cursor)
            }
        };
        let text = &self.drawn.borrow().as_ref()?.lines.text.clone();
        let boundary = text.floor_char_boundary(range.start)..text.floor_char_boundary(range.end);
        (!boundary.is_empty()).then_some(boundary)
    }
}

/// What to put at the start of a strip, by its place in `Diff::strips`.
type StripButtons = Rc<dyn Fn(usize, &mut Window, &mut App) -> Option<AnyElement>>;

pub struct LinesView {
    id: SharedString,
    lines: Rc<Lines>,
    font: Option<CodeFont>,
    on_pick: Option<OnPick>,
    marked: Option<LineSelection>,
    strip_buttons: Option<StripButtons>,
}

pub struct Prepared {
    layout: Rc<Layout>,
    hitbox: Hitbox,
    /// The numbers, where lines can be picked by them.
    numbers: Option<Hitbox>,
    /// The rows in sight.
    rows: Vec<(usize, SharedString, AnyElement, TextLayout)>,
    strips: Vec<AnyElement>,
}

impl LinesView {
    /// Sets the text in this font.
    pub fn font(mut self, font: CodeFont) -> Self {
        self.font = Some(font);
        self
    }

    /// Lets lines be picked by their numbers, with a click or a drag, and calls this with each selection.
    /// The last one stays marked.
    pub fn on_pick(mut self, on_pick: impl Fn(LineSelection, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(on_pick));
        self
    }

    /// Marks lines, rather than those picked last.
    pub fn marked(mut self, lines: Option<LineSelection>) -> Self {
        self.marked = lines;
        self
    }

    /// Puts what this returns at the start of each strip.
    pub fn strip_buttons(
        mut self,
        buttons: impl Fn(usize, &mut Window, &mut App) -> Option<AnyElement> + 'static,
    ) -> Self {
        self.strip_buttons = Some(Rc::new(buttons));
        self
    }

    fn text_font(&self, window: &Window) -> TextFont {
        if let Some(font) = &self.font {
            return font.text_font(window);
        }
        let style = window.text_style();
        let size = style.font_size.to_pixels(window.rem_size());
        let line_height = window.pixel_snap(style.line_height.to_pixels(size.into(), window.rem_size()));
        TextFont { font: style.font(), size, line_height }
    }

    /// What the text of a row is drawn with, on top of the style around it.
    fn text_style(&self, font: &TextFont) -> TextStyleRefinement {
        let own = self.font.is_some();
        TextStyleRefinement {
            white_space: Some(WhiteSpace::Nowrap),
            font_family: own.then(|| font.font.family.clone()),
            font_size: own.then(|| font.size.into()),
            line_height: own.then(|| font.line_height.into()),
            ..Default::default()
        }
    }

    /// The text of a row and its colours.
    fn row_text(
        &self,
        layout: &Layout,
        row: &RowPlace,
    ) -> (SharedString, Vec<(Range<usize>, HighlightStyle)>) {
        let start = self.lines.lines[row.line].start;
        let line = layout.line_text(&self.lines, row);
        let part = start + line.to_source(row.range.start)..start + line.to_source(row.range.end);
        let mut colors = Vec::new();
        self.lines.colors_in(&part, |part, color| {
            let place = |at: usize| line.to_drawn(at - start).clamp(row.range.start, row.range.end);
            let part = place(part.start) - row.range.start..place(part.end) - row.range.start;
            colors.push((part, HighlightStyle::color(color)));
        });
        (line.part(row.range.clone()).into(), colors)
    }

    /// The part of the text that is in the row, from its first to its last pixel. None without any, but
    /// for a line that is empty.
    fn part_in_row(
        &self,
        part: &Range<usize>,
        layout: &Layout,
        row: &RowPlace,
        text: &TextLayout,
    ) -> Option<(Range<Pixels>, bool)> {
        let range = self.lines.lines[row.line].clone();
        if part.start > range.end || part.end < range.start {
            return None;
        }
        let line = layout.line_text(&self.lines, row);
        let place = |at: usize| line.to_drawn(at.clamp(range.start, range.end) - range.start);
        let (start, end) = (place(part.start).max(row.range.start), place(part.end).min(row.range.end));
        // Whether it goes on past the row.
        let goes_on = place(part.end) > row.range.end || part.end > range.end;
        if start > end || start == end && !(goes_on && start == row.range.start) {
            return None;
        }
        let x = |at: usize| text.position_for_index(at - row.range.start).map(|point| point.x);
        Some((x(start)?..x(end)?, goes_on))
    }

    /// Behind the text: the changes, what of them is new, the lines marked, and the selection.
    fn paint_backgrounds(
        &self,
        bounds: Bounds<Pixels>,
        prepared: &Prepared,
        marked: Option<LineSelection>,
        selected: Option<Range<usize>>,
        look: &Look,
        window: &mut Window,
    ) {
        let Prepared { layout, rows, .. } = prepared;
        let top = |row: &RowPlace| bounds.top() + row.top;
        if let Some(diff) = self.lines.diff_marks() {
            let change = |ix: usize| diff.marks[layout.rows[ix].line].change;
            // As one band, without seams between its rows.
            for band in rows.chunk_by(|(a, ..), (b, ..)| {
                change(*a) == change(*b) && layout.rows[*b].top - layout.rows[*a].top == layout.line_height
            }) {
                let Some(change) = change(band[0].0) else { continue };
                let color = change.color(look);
                let origin = point(bounds.left(), top(&layout.rows[band[0].0]));
                let height = layout.line_height * band.len() as f32;
                window.paint_quad(fill(
                    Bounds::new(origin, size(bounds.size.width, height)),
                    color.opacity(0.12),
                ));
                window.paint_quad(fill(Bounds::new(origin, size(BAR, height)), color));
            }
            for (ix, _, _, text) in rows {
                let row = &layout.rows[*ix];
                let mark = &diff.marks[row.line];
                let Some((change, emphasis)) = mark.change.zip(mark.emphasis.clone()) else { continue };
                let start = self.lines.lines[row.line].start;
                let part = start + emphasis.start..start + emphasis.end;
                if let Some((x, _)) = self.part_in_row(&part, layout, row, text) {
                    let bounds = Bounds::from_corners(
                        point(x.start, top(row)),
                        point(x.end, top(row) + layout.line_height),
                    );
                    window.paint_quad(fill(bounds, change.color(look).opacity(0.18)).corner_radii(px(3.)));
                }
            }
        }
        if let Some(marked) = marked {
            for (ix, ..) in rows {
                let row = &layout.rows[*ix];
                if marked.contains(self.lines.numbers(row.line)) {
                    let origin = point(bounds.left(), top(row));
                    let band = |width| Bounds::new(origin, size(width, layout.line_height));
                    window.paint_quad(fill(band(bounds.size.width), look.link.opacity(0.16)));
                    window.paint_quad(fill(band(BAR), look.link));
                }
            }
        }
        let Some(selected) = selected else { return };
        for (ix, _, _, text) in rows {
            let row = &layout.rows[*ix];
            if let Some((x, goes_on)) = self.part_in_row(&selected, layout, row, text) {
                let end = if goes_on { bounds.left() + layout.text.end } else { x.end };
                let bounds = Bounds::from_corners(
                    point(x.start, top(row)),
                    point(end.max(x.start), top(row) + layout.line_height),
                );
                window.paint_quad(fill(bounds, look.selection));
            }
        }
    }

    /// The numbers and signs of the rows that start a line.
    fn paint_gutter(
        &self,
        origin: Point<Pixels>,
        prepared: &Prepared,
        look: &Look,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Prepared { layout, rows, .. } = prepared;
        let font = self.text_font(window);
        let mut paint = |text: SharedString, x: Pixels, y: Pixels, ends_at_x: bool, color: Hsla| {
            let run = TextRun {
                len: text.len(),
                font: font.font.clone(),
                color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = window.text_system().shape_line(text, font.size, &[run], None);
            let x = if ends_at_x { x - line.width() } else { x };
            let _ = line.paint(origin + point(x, y), layout.line_height, TextAlign::Left, None, window, cx);
        };
        for (ix, ..) in rows {
            let row = &layout.rows[*ix];
            if row.range.start > 0 {
                continue;
            }
            match &self.lines.gutter {
                Gutter::None => {}
                Gutter::Prompt(sign) => {
                    if row.line == 0 {
                        paint((*sign).into(), px(0.), row.top, false, look.faint);
                    }
                }
                Gutter::Numbers(first) => {
                    let number = (first + row.line).to_string();
                    paint(
                        number.into(),
                        layout.number_ends[1].unwrap_or_default(),
                        row.top,
                        true,
                        look.faint,
                    );
                }
                Gutter::Diff(diff) => {
                    let mark = &diff.marks[row.line];
                    let color = if mark.change.is_some() { look.muted } else { look.muted.opacity(0.5) };
                    for (number, end) in mark.numbers.iter().zip(layout.number_ends) {
                        if let Some((number, end)) = number.zip(end) {
                            paint(number.to_string().into(), end, row.top, true, color);
                        }
                    }
                    if let Some(change) = mark.change {
                        paint(change.sign().into(), layout.sign, row.top, false, change.color(look));
                    }
                }
            }
        }
    }
}

impl Change {
    fn color(self, look: &Look) -> Hsla {
        match self {
            Self::Added => look.done,
            Self::Removed => look.error,
        }
    }

    fn sign(self) -> &'static str {
        match self {
            Self::Added => "+",
            Self::Removed => "−",
        }
    }
}

impl Element for LinesView {
    type RequestLayoutState = ();
    type PrepaintState = Prepared;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone().into())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, ()) {
        let (lines, font) = (self.lines.clone(), self.text_font(window));
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let id = window.request_measured_layout(style, move |known, available, window, _| {
            let width = known.width.or(match available.width {
                AvailableSpace::Definite(width) => Some(width),
                AvailableSpace::MinContent | AvailableSpace::MaxContent => None,
            });
            match width {
                Some(width) => size(width, lines.layout(width, &font, window).height),
                None => size(px(0.), font.line_height * lines.len() as f32),
            }
        });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepared {
        self.lines.color(window.current_view(), cx);
        let font = self.text_font(window);
        let layout = self.lines.layout(bounds.size.width, &font, window);
        let mask = window.content_mask().bounds;
        let (top, bottom) = (mask.top() - bounds.top(), mask.bottom() - bounds.top());
        let available = size(AvailableSpace::MaxContent, AvailableSpace::MinContent);
        let mut rows = Vec::new();
        window.with_text_style(Some(self.text_style(&font)), |window| {
            for ix in layout.rows_between(top, bottom) {
                #[cfg(test)]
                crate::views::renders::count(&crate::views::renders::LINES);
                let row = &layout.rows[ix];
                let (text, colors) = self.row_text(&layout, row);
                let styled = StyledText::new(text.clone()).with_highlights(colors);
                let text_layout = styled.layout().clone();
                let mut element = styled.into_any_element();
                element.layout_as_root(available, window, cx);
                element.prepaint_at(bounds.origin + point(layout.text_start(row), row.top), window, cx);
                rows.push((ix, text, element, text_layout));
            }
        });
        let look = Look::of(cx);
        let mut strips = Vec::new();
        for (ix, y) in &layout.strips {
            if *y + STRIP <= top || *y >= bottom {
                continue;
            }
            let label =
                self.lines.diff_marks().map(|diff| diff.strips[*ix].label.clone()).unwrap_or_default();
            let buttons = self.strip_buttons.as_ref().and_then(|buttons| buttons(*ix, window, cx));
            let mut strip = h_flex()
                .mx_2()
                .my_1()
                .h(STRIP - px(8.))
                .w(bounds.size.width - px(16.))
                .rounded(px(8.))
                .bg(look.hover)
                .pr_2()
                .text_size(MICRO)
                .text_color(look.muted)
                .child(div().flex_none().min_w(layout.text.start - px(8.)).children(buttons))
                .child(div().min_w_0().truncate().child(label))
                .into_any_element();
            strip.layout_as_root(bounds.size.into(), window, cx);
            strip.prepaint_at(bounds.origin + point(px(0.), *y), window, cx);
            strips.push(strip);
        }
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let numbers = self.on_pick.is_some().then(|| {
            let area = size(layout.text.start - layout.digit, bounds.size.height);
            window.insert_hitbox(Bounds::new(bounds.origin, area), HitboxBehavior::Normal)
        });
        Prepared { layout, hitbox, numbers, rows, strips }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepared: &mut Prepared,
        window: &mut Window,
        cx: &mut App,
    ) {
        let selection = window.use_keyed_state("selection", cx, |window, cx| Selection::new(window, cx));
        let handle = selection.read(cx).handle.clone();
        let layout = prepared.layout.clone();
        let row_bounds = |ix: usize| {
            let origin = bounds.origin + point(layout.text.start, layout.rows[ix].top);
            Bounds::new(origin, size(layout.text.end - layout.text.start, layout.line_height))
        };
        let mask = window.content_mask().bounds;
        let in_sight = prepared.rows.iter().map(|(ix, ..)| row_bounds(*ix).intersect(&mask)).collect();
        // A point outside of any text belongs to the last one that starts above it, which has to go by what
        // is in sight. A pixel more on the sides where there is more says that a drag can scroll there.
        let known = bounds.intersect(&mask.dilate(px(1.)));
        let registration = TextSelectionRegistration::new(prepared.hitbox.clone(), known)
            .with_scroll_offset(bounds.origin - known.origin)
            .with_text_bounds(in_sight)
            .with_rendered_element(&handle, window, cx)
            .in_paint_order();
        selection.read(cx).drawn.replace(Some(Drawn {
            lines: self.lines.clone(),
            layout: layout.clone(),
            rows: prepared.rows.iter().map(|(ix, _, _, text)| (*ix, text.clone())).collect(),
        }));
        handle.register(registration, window, cx);
        // For the word under a double click.
        let runs = prepared.rows.iter().map(|(ix, text, _, layout)| {
            TextSelectionRun::new(text.clone(), layout.clone(), row_bounds(*ix))
                .with_document_order(*ix as u64)
        });
        handle.update_runs(&runs.collect::<Vec<_>>(), cx);
        window.set_cursor_style(CursorStyle::IBeam, &prepared.hitbox);

        let look = Look::of(cx);
        let mut marked = self.marked.or(self.lines.picked.get());
        #[cfg(test)]
        testing::drawn(&self.id, &self.lines, &layout, bounds, mask, marked);
        let mut hovered = None;
        if let Some((on_pick, numbers)) = self.on_pick.clone().zip(prepared.numbers.as_ref()) {
            let picking = window.use_keyed_state("picking", cx, |_, _| Picking::default());
            let area = Area { lines: self.lines.clone(), layout: layout.clone(), bounds, sight: mask };
            picking::listen(&picking, area, &prepared.hitbox, numbers, on_pick, window, cx);
            let picking = picking.read(cx);
            marked = picking.dragged().or(marked);
            let is_marked = |line| marked.is_some_and(|marked| marked.contains(self.lines.numbers(line)));
            hovered = picking.hovered().filter(|line| !is_marked(*line));
        }
        let selected = selection.read(cx).range(cx);
        self.paint_backgrounds(bounds, prepared, marked, selected, &look, window);
        for strip in &mut prepared.strips {
            strip.paint(window, cx);
        }
        self.paint_gutter(bounds.origin, prepared, &look, window, cx);
        for (_, _, text, _) in &mut prepared.rows {
            text.paint(window, cx);
        }
        let first = |(ix, ..): &&(usize, _, _, _)| {
            let row = &layout.rows[*ix];
            Some(row.line) == hovered && row.range.start == 0
        };
        if let Some((ix, ..)) = prepared.rows.iter().find(first) {
            let (right, top) = (bounds.left() + layout.sign, bounds.top() + layout.rows[*ix].top);
            picking::paint_button(right, top, layout.line_height, &look, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Empty, TestAppContext, black, px, white};

    use super::{CodeFont, Lines, MAX_ROW, expand};
    use crate::views::diff::{from_content, from_patch};

    /// More of them with `ROUNDS=1000000`.
    #[gpui::test]
    fn whatever_the_text_its_rows_have_all_of_it_and_places_lead_back(cx: &mut TestAppContext) {
        const PIECES: [&str; 26] = [
            "a",
            "word ",
            " ",
            "    ",
            "\t",
            "\r",
            "\n",
            "\n",
            "\0",
            "\u{1b}[1m",
            "\u{202e}",
            "\u{2067}",
            "\u{200d}",
            "\u{fe0f}",
            "\u{feff}",
            "é",
            "a\u{301}\u{302}",
            "العربية",
            "日本語",
            "👩\u{200d}💻",
            "👨‍👩‍👧‍👦",
            "🇪🇸",
            "क\u{94d}",
            "\u{2028}",
            "x-y_z/",
            "\u{e0061}",
        ];
        cx.update(crate::app::init);
        let (_, cx) = cx.add_window_view(|_, _| Empty);
        let mut seed = 5_u64;
        let mut random = |below: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize % below
        };
        let rounds = std::env::var("ROUNDS").ok().and_then(|rounds| rounds.parse().ok()).unwrap_or(2_000);
        for round in 0..rounds {
            let mut text: String = (0..random(40)).map(|_| PIECES[random(PIECES.len())]).collect();
            if round % 100 == 0 {
                text += &["\u{301}", "\u{200d}👩", "x", "\t"][random(4)].repeat(MAX_ROW + random(MAX_ROW));
            }
            let lines = match round % 4 {
                0 => Lines::plain(text),
                1 => Lines::prompted("$", text),
                2 => Lines::code(text, random(2) * u32::MAX as usize + 1, "a.rs"),
                _ => from_content(&text).lines("a.rs"),
            };
            let width = px([0., 1., 30., 200., 5000.][random(5)]);
            cx.update(|window, cx| {
                let font = CodeFont::new(px(13.), cx);
                let layout = lines.layout(width, &font.text_font(window), window);
                let mut rows = layout.rows.iter().peekable();
                for ix in 0..lines.len() {
                    let (line, drawn) = (lines.line(ix), expand(lines.line(ix)));
                    assert_eq!(lines.top_of(ix, width, &font, window), rows.peek().unwrap().top);
                    let mut end = 0;
                    while let Some(row) = rows.next_if(|row| row.line == ix) {
                        assert!(row.range.start == end && row.range.len() <= MAX_ROW, "{line:?}");
                        end = row.range.end;
                        let text = layout.line_text(&lines, row);
                        assert_eq!(text.part(row.range.clone()), drawn[row.range.clone()], "{line:?}");
                        // Any character of the row leads to one of the line, and that to where it is drawn.
                        let places = row.range.clone().step_by(1 + row.range.len() / 20);
                        for at in places.filter(|at| drawn.is_char_boundary(*at)) {
                            let source = text.to_source(at);
                            assert!(line.is_char_boundary(source), "{line:?}");
                            assert!(text.to_drawn(source) <= at, "{line:?}");
                            assert_eq!(text.to_source(text.to_drawn(source)), source, "{line:?}");
                        }
                    }
                    assert_eq!(end, drawn.len(), "{line:?}");
                }
                assert!(rows.next().is_none());
            });
        }
    }

    #[test]
    fn lines_with_more_around_them_keep_their_colours() {
        let before = from_patch("@@ -3,2 +3,2 @@\n-three\n+3\n four\n").lines("a.rs");
        let after = from_patch("@@ -2,4 +2,4 @@\n two\n-three\n+3\n four\n five\n").lines("a.rs");
        before.colors.replace(vec![(0..5, black()), (6..7, white()), (8..10, black()), (10..12, white())]);
        after.go_on_from(&before);
        let colors = after.colors.borrow();
        let parts: Vec<_> = colors.iter().map(|(part, _)| &after.text[part.clone()]).collect();
        assert_eq!(parts, ["three", "3", "fo", "ur"]);
        assert_eq!(colors[2], (10 + 2..10 + 4, black()));
    }
}
