//! The files of a diff, one under the other, each under a header that stays in sight while its lines
//! scroll: what the Changes tab and those of pull requests share.
//!
//! It is one list for all that scrolls in the tab: what the tab puts first (`set_lead`), the names of the
//! files, and for each its header and its lines, of which only those in sight are drawn. Every row's height
//! is known, so a file or line never drawn can be scrolled to.
//!
//! What is read stays where it is when anything else changes: before a change the rows and lines in sight
//! are noted (`Reading`), and the first of them that is still there is put where it was.
//!
//! `context.rs` has which of the lines around the changes are shown, and `expansion.rs` what shows more.

mod context;
mod expansion;

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::patch::count_lines;
use pi_code_client::protocol::{FileDiff, FileStatus, GitDiff};
use pi_code_client::turns::FileCounts;

use self::context::Expanded;
use self::expansion::Around;
pub use self::expansion::Outdated;
use super::file_row::{file_counts, file_label, file_path, status_badge};
use super::references::{Revs, add_reference, change_reference};
use crate::store::Store;
use crate::views::lines::{CodeFont, LineSelection, Lines};
use crate::views::look::{Look, MICRO, MICRO_LINE};

/// The header of a file.
const HEADER: Pixels = px(36.);
/// A file in the list of names.
const NAME: Pixels = px(28.);
/// Under the last file.
const END: Pixels = px(24.);

/// Stands for a file for as long as it has the same path. One that was taken out of git and is still on disk
/// is there twice: deleted, and untracked.
pub type FileKey = SharedString;

fn key_of(file: &FileDiff) -> FileKey {
    let deleted = if file.status == FileStatus::Deleted { "deleted" } else { "" };
    // No path has a zero in it.
    format!("{deleted}\0{}", file.path).into()
}

/// What is shown of a patch, and how much it changes. In the background, as it can be long.
fn read_patch(patch: &str) -> (Expanded, FileCounts) {
    (context::read(patch), count_lines(patch))
}

struct StackFile {
    diff: FileDiff,
    counts: Option<FileCounts>,
    /// None without a patch.
    lines: Option<Rc<Lines>>,
    is_open: bool,
    around: Around,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Row {
    Lead,
    /// The file's name in the list.
    Name(usize),
    Header(usize),
    Body(usize),
    End,
}

/// Something in sight.
enum Spot {
    Name(FileKey),
    Header(FileKey),
    Line(FileKey, Rc<Lines>, usize),
}

/// What is in sight, from the top, and how far below the top of the view.
type Reading = Vec<(Spot, Pixels)>;

type Lead = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

pub struct FileStack {
    store: Entity<Store>,
    list: ListState,
    lead: Option<Lead>,
    /// In the order of the diff.
    keys: Vec<FileKey>,
    files: HashMap<FileKey, StackFile>,
    revs: Revs,
    /// The width and font that the rows were last laid out in.
    laid: Option<(Pixels, CodeFont)>,
    /// What to put back in its place at the next frame.
    pinned: Option<Reading>,
    /// Reads the patches of the diff to show next.
    reading_patches: Option<Task<()>>,
}

impl FileStack {
    pub fn new(store: Entity<Store>) -> Self {
        // Each row's height is found at once: that of lines is without drawing them.
        let list = ListState::new(2, ListAlignment::Top, px(0.)).measure_all();
        Self {
            store,
            list,
            lead: None,
            keys: Vec::new(),
            files: HashMap::new(),
            revs: Revs::default(),
            laid: None,
            pinned: None,
            reading_patches: None,
        }
    }

    /// Draws `lead` above the files, scrolling with them.
    pub fn set_lead(&mut self, lead: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) {
        self.lead = Some(Rc::new(lead));
    }

    /// Finds the height of what the tab puts first anew. The list knows only of what it draws, so a tab says when
    /// that may be another one, also out of sight. What is in sight stays in place.
    pub fn remeasure_lead(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.pin(window);
        self.list.remeasure_items(0..1);
        cx.notify();
    }

    /// Shows the files of `diff` in the place of those before, once its patches are read, which is done in
    /// the background. What is in sight stays in place, a file that was closed stays closed, and one with
    /// the same patch keeps its lines, with those shown around them. `is_pinned` says that the new side is a
    /// commit that isn't on disk.
    pub fn show(&mut self, diff: GitDiff, is_pinned: bool, window: &mut Window, cx: &mut Context<Self>) {
        let is_known = |file: &FileDiff| {
            self.files.get(&key_of(file)).is_some_and(|known| known.diff.patch == file.patch)
        };
        let patches: Vec<Option<Arc<str>>> =
            diff.files.iter().map(|file| file.patch.clone().filter(|_| !is_known(file))).collect();
        let read = cx.background_executor().spawn(async move {
            let read = |patch: Option<Arc<str>>| patch.map(|patch| read_patch(&patch));
            patches.into_iter().map(read).collect::<Vec<_>>()
        });
        self.reading_patches = Some(cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            let _ = this.update_in(cx, |this, window, cx| this.take_in(diff, read, is_pinned, window, cx));
        }));
    }

    fn take_in(
        &mut self,
        diff: GitDiff,
        read: Vec<Option<(Expanded, FileCounts)>>,
        is_pinned: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.pin(window);
        let mut known = std::mem::take(&mut self.files);
        let keys: Vec<_> = diff.files.iter().map(key_of).collect();
        let has_same_files = keys == self.keys;
        self.keys = keys;
        let mut changed = Vec::new();
        for (ix, (diff, read)) in diff.files.into_iter().zip(read).enumerate() {
            let before = known.remove(&self.keys[ix]);
            if before.as_ref().is_none_or(|before| before.diff != diff) {
                changed.push(ix);
            }
            let is_open = before.as_ref().is_none_or(|file| file.is_open);
            // Only one of two files with the same key can go on from what was known.
            let is_known = before.as_ref().is_some_and(|before| before.diff.patch == diff.patch);
            let read = read.or_else(|| diff.patch.as_deref().filter(|_| !is_known).map(read_patch));
            let file = match (read, before) {
                (Some((Expanded { diff: text, gaps }, counts)), _) => {
                    let lines = Some(Rc::new(text.lines(&diff.path)));
                    let around = Around::new(gaps);
                    StackFile { diff, counts: Some(counts), lines, is_open, around }
                }
                (None, Some(before)) if diff.patch.is_some() => StackFile { diff, ..before },
                (None, _) => {
                    StackFile { diff, counts: None, lines: None, is_open, around: Around::default() }
                }
            };
            self.files.insert(self.keys[ix].clone(), file);
        }
        self.revs = Revs { old: diff.old_rev, new: diff.new_rev, is_pinned };
        if has_same_files {
            // What the tab puts first can have the totals.
            self.list.remeasure_items(0..1);
            changed.into_iter().for_each(|file| self.remeasure(file));
        } else {
            let place = self.list.logical_scroll_top();
            self.list.reset(self.row_count());
            self.list.scroll_to(place);
        }
        cx.notify();
    }

    /// Goes back to showing no file, for a diff that has nothing to do with the last one: what was closed in
    /// that and the place in it are forgotten.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.reading_patches = None;
        self.keys.clear();
        self.files.clear();
        self.pinned = None;
        self.list.reset(self.row_count());
        cx.notify();
    }

    pub fn len(&self) -> usize {
        self.keys.len()
    }

    /// The lines added and removed in all files.
    pub fn counts(&self) -> FileCounts {
        self.files.values().filter_map(|file| file.counts).fold(FileCounts::default(), |sum, file| {
            FileCounts {
                additions: sum.additions + file.additions,
                deletions: sum.deletions + file.deletions,
            }
        })
    }

    /// Shows other lines of a file: those of its patch with more around them. What is in sight stays in place.
    fn set_lines(&mut self, key: &FileKey, lines: Rc<Lines>, window: &Window, cx: &mut Context<Self>) {
        self.pin(window);
        if let Some(file) = self.files.get_mut(key) {
            if let Some(before) = &file.lines {
                lines.go_on_from(before);
            }
            file.lines = Some(lines);
            self.remeasure_key(key);
            cx.notify();
        }
    }

    fn has_names(&self) -> bool {
        self.keys.len() > 1
    }

    fn row_count(&self) -> usize {
        self.header_row(self.keys.len()) + 1
    }

    /// The place in the list of a file's header, which its lines come after.
    fn header_row(&self, file: usize) -> usize {
        1 + if self.has_names() { self.keys.len() } else { 0 } + 2 * file
    }

    fn row(&self, ix: usize) -> Row {
        let first = self.header_row(0);
        match ix {
            0 => Row::Lead,
            ix if ix < first => Row::Name(ix - 1),
            ix if ix >= self.header_row(self.keys.len()) => Row::End,
            ix if (ix - first).is_multiple_of(2) => Row::Header((ix - first) / 2),
            ix => Row::Body((ix - first) / 2),
        }
    }

    fn place(&self, key: &FileKey) -> Option<usize> {
        self.keys.iter().position(|other| other == key)
    }

    /// Has the height of a file's lines found anew.
    fn remeasure(&self, file: usize) {
        let body = self.header_row(file) + 1;
        self.list.remeasure_items(body..body + 1);
    }

    fn remeasure_key(&self, key: &FileKey) {
        if let Some(file) = self.place(key) {
            self.remeasure(file);
        }
    }

    /// Whether a file is opened or closed. Closing one whose header stays in sight goes to where that is:
    /// else the view would be somewhere past it.
    fn toggle(&mut self, key: &FileKey, cx: &mut Context<Self>) {
        let Some(header) = self.place(key).map(|file| self.header_row(file)) else { return };
        let Some(file) = self.files.get_mut(key) else { return };
        file.is_open = !file.is_open;
        let ListOffset { item_ix, offset_in_item } = self.list.logical_scroll_top();
        if (item_ix, offset_in_item) > (header, px(0.)) {
            self.pinned = Some(vec![(Spot::Header(key.clone()), px(0.))]);
        }
        self.remeasure_key(key);
        cx.notify();
    }

    /// Opens a file and scrolls it to the top.
    fn go_to(&mut self, key: &FileKey, cx: &mut Context<Self>) {
        if let Some(file) = self.files.get_mut(key) {
            file.is_open = true;
            self.pinned = Some(vec![(Spot::Header(key.clone()), px(0.))]);
            self.remeasure_key(key);
            cx.notify();
        }
    }

    /// Notes what is in sight, unless that has to be put in its place still.
    fn pin(&mut self, window: &Window) {
        if self.pinned.is_none() {
            self.pinned = Some(self.reading(window));
        }
    }

    fn reading(&self, window: &Window) -> Reading {
        let mut reading = Vec::new();
        let ListOffset { item_ix, offset_in_item } = self.list.logical_scroll_top();
        let Some((width, font)) = self.laid.as_ref().filter(|_| (item_ix, offset_in_item) != (0, px(0.)))
        else {
            return reading;
        };
        let view = self.list.viewport_bounds();
        for ix in item_ix..self.list.item_count() {
            let Some(row) = self.list.bounds_for_item(ix).filter(|row| row.top() < view.bottom()) else {
                break;
            };
            let y = row.top() - view.top();
            match self.row(ix) {
                Row::Lead | Row::End => {}
                Row::Name(file) => reading.push((Spot::Name(self.keys[file].clone()), y)),
                // One above the top still shows, but not in its place.
                Row::Header(file) if y >= px(0.) => {
                    reading.push((Spot::Header(self.keys[file].clone()), y));
                }
                Row::Header(_) => {}
                Row::Body(file) => {
                    let key = &self.keys[file];
                    let Some(lines) = self.shown_lines(key) else { continue };
                    let in_sight = HEADER - y..view.size.height - y;
                    let starts = lines.starting_between(in_sight, *width, font, window);
                    reading.extend(
                        starts
                            .into_iter()
                            .map(|(line, top)| (Spot::Line(key.clone(), lines.clone(), line), y + top)),
                    );
                }
            }
        }
        reading
    }

    /// The lines of a file, while it is open.
    fn shown_lines(&self, key: &FileKey) -> Option<&Rc<Lines>> {
        self.files.get(key).filter(|file| file.is_open)?.lines.as_ref().filter(|lines| lines.len() > 0)
    }

    /// Where the spot is: its row, and how far below the row's top.
    fn find(&self, spot: &Spot, width: Pixels, font: &CodeFont, window: &Window) -> Option<(usize, Pixels)> {
        match spot {
            Spot::Name(key) => Some((1 + self.place(key).filter(|_| self.has_names())?, px(0.))),
            Spot::Header(key) => Some((self.header_row(self.place(key)?), px(0.))),
            Spot::Line(key, before, line) => {
                let lines = self.shown_lines(key)?;
                let line = if Rc::ptr_eq(lines, before) { *line } else { same_line(before, *line, lines)? };
                let row = self.header_row(self.place(key)?) + 1;
                Some((row, lines.top_of(line, width, font, window)))
            }
        }
    }

    /// Brings the list up to the width it is about to be drawn in, and puts what was pinned in its place.
    fn settle(this: &Entity<Self>, width: Pixels, window: &mut Window, cx: &mut App) {
        let place = this.update(cx, |this, cx| {
            let font = CodeFont::new(this.store.read(cx).preferences.read(cx).diff_font_size(), cx);
            if this.laid.as_ref() != Some(&(width, font.clone())) {
                this.pin(window);
                this.laid = Some((width, font.clone()));
                this.list.remeasure_items(0..this.list.item_count());
            }
            let reading = this.pinned.take()?;
            let place = |(spot, y): &(Spot, Pixels)| {
                let (row, inside) = this.find(spot, width, &font, window)?;
                Some((row, inside - *y))
            };
            reading.iter().find_map(place)
        });
        let Some((mut row, mut offset)) = place else { return };
        while offset < px(0.) && row > 0 {
            row -= 1;
            // Laid out here, where nothing is being updated: what the tab puts first reads the tab.
            let mut above = this.update(cx, |this, cx| this.render_row(row, cx));
            let room = size(AvailableSpace::Definite(width), AvailableSpace::MinContent);
            offset += above.layout_as_root(room, window, cx).height;
        }
        this.read(cx).list.scroll_to(ListOffset { item_ix: row, offset_in_item: offset.max(px(0.)) });
    }

    /// The file whose header stays in sight though it is above the top, and where to draw it: the end of the
    /// file pushes it out.
    fn stuck(&self) -> Option<(usize, Pixels)> {
        let ListOffset { item_ix, offset_in_item } = self.list.logical_scroll_top();
        let file = match self.row(item_ix) {
            Row::Header(file) if offset_in_item > px(0.) => file,
            Row::Body(file) => file,
            _ => return None,
        };
        let end = self.list.bounds_for_item(self.header_row(file) + 1).map(|body| body.bottom());
        let room = end.map(|end| end - self.list.viewport_bounds().top() - HEADER);
        Some((file, room.map_or(px(0.), |room| room.min(px(0.)))))
    }

    fn render_row(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        #[cfg(test)]
        crate::views::renders::count(&crate::views::renders::STACK_ROWS);
        match self.row(ix) {
            Row::Lead => LeadRow(self.lead.clone()).into_any_element(),
            Row::Name(file) => self.render_name(file, cx),
            Row::Header(file) => self.render_header(file, "file", cx),
            Row::Body(file) => self.render_body(file, cx),
            Row::End => div().h(END).into_any_element(),
        }
    }

    fn render_name(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let look = Look::of(cx);
        let key = self.keys[ix].clone();
        let file = &self.files[&key];
        let id = |name: &'static str| ElementId::NamedChild(Arc::new(name.into()), key.clone());
        let line = h_flex()
            .id(id("name"))
            .test_support()
            .role(Role::Link)
            .aria_label(format!("Go to {}", file_label(&file.diff)))
            .h(NAME)
            .px_1p5()
            .gap_2()
            .rounded(cx.theme().radius)
            .cursor_pointer()
            .hover(|line| line.bg(look.hover))
            .child(status_badge(file.diff.status, &look))
            .child(file_path(id("name-path"), &file.diff, &look))
            .children(file_counts(&file.diff, file.counts, &look))
            .on_click(cx.listener(move |this, _, _, cx| this.go_to(&key, cx)));
        let (is_first, is_last) = (ix == 0, ix + 1 == self.keys.len());
        div()
            .px_1p5()
            .when(is_first, |row| row.pt_1p5())
            .when(is_last, |row| row.pb_1p5())
            .child(line)
            .into_any_element()
    }

    /// `name` tells the header in its place from the one that stays in sight.
    fn render_header(&self, ix: usize, name: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let look = Look::of(cx);
        let key = self.keys[ix].clone();
        let file = &self.files[&key];
        let chevron = if file.is_open { IconName::ChevronDown } else { IconName::ChevronRight };
        let id = |part: &'static str| {
            let of_header = ElementId::NamedChild(Arc::new(name.into()), part.into());
            ElementId::NamedChild(Arc::new(of_header), key.clone())
        };
        h_flex()
            .id(id("header"))
            .test_support()
            .role(Role::Button)
            .aria_label(file_label(&file.diff))
            .aria_expanded(file.is_open)
            .w_full()
            .h(HEADER)
            .pl_2()
            .pr_3()
            .gap_2()
            .bg(cx.theme().background)
            .cursor_pointer()
            // The lines under it take no click, but the wheel still turns them.
            .block_mouse_except_scroll()
            .child(Icon::new(chevron).size(px(16.)).flex_none().text_color(look.muted))
            .child(status_badge(file.diff.status, &look))
            .child(file_path(id("path"), &file.diff, &look))
            .children(file_counts(&file.diff, file.counts, &look))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle(&key, cx)))
            .into_any_element()
    }

    fn render_body(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let look = Look::of(cx);
        let key = &self.keys[ix];
        let file = &self.files[key];
        let row = div().w_full().border_b_1().border_color(look.hairline);
        if !file.is_open {
            return row.into_any_element();
        }
        let note = match &file.lines {
            _ if file.diff.binary => "Binary file, no text diff.",
            _ if file.diff.too_large => "This diff is too large to show here (over 1 MB).",
            Some(lines) if lines.len() > 0 => {
                let lines = self.render_lines(key, lines, cx);
                return row.text_color(look.subtle).child(lines).into_any_element();
            }
            _ => "No textual changes.",
        };
        let note = div().px_3().py_2().text_size(MICRO).line_height(MICRO_LINE).child(note);
        row.text_color(look.muted).child(note).into_any_element()
    }

    fn render_lines(
        &self,
        key: &FileKey,
        lines: &Rc<Lines>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let font = CodeFont::new(self.store.read(cx).preferences.read(cx).diff_font_size(), cx);
        let this = cx.weak_entity();
        let buttons = {
            let (this, key) = (this.clone(), key.clone());
            move |strip: usize, _: &mut Window, cx: &mut App| {
                Self::strip_buttons(&this.upgrade()?, &key, strip, cx).map(Div::into_any_element)
            }
        };
        let picked = {
            let key = key.clone();
            move |lines: LineSelection, window: &mut Window, cx: &mut App| {
                let Some(this) = this.upgrade() else { return };
                let this = this.read(cx);
                let Some(file) = this.files.get(&key) else { return };
                let (store, reference) =
                    (this.store.clone(), change_reference(&file.diff, &this.revs, lines));
                add_reference(&store, &reference, window, cx);
            }
        };
        lines.view(format!("diff:{key}").into()).font(font).on_pick(picked).strip_buttons(buttons)
    }
}

/// The line of `after` that is `line` of `before`. The old side of a change stays as it is while files are
/// edited, so a line goes by its number there, and a new one by where it is now.
fn same_line(before: &Lines, line: usize, after: &Lines) -> Option<usize> {
    let sides = before.numbers(line);
    let side = if sides[0].is_some() { 0 } else { 1 };
    let number = sides[side]?;
    let is_same = |other: &usize| {
        after.numbers(*other)[side] == Some(number) && after.line(*other) == before.line(line)
    };
    (0..after.len()).find(is_same)
}

/// What the tab puts first. An element of its own, so that it is made once the stack isn't being updated: the
/// tab may read it.
#[derive(IntoElement)]
struct LeadRow(Option<Lead>);

impl RenderOnce for LeadRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        div().w_full().children(self.0.map(|lead| lead(window, cx)))
    }
}

impl Render for FileStack {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        let settle = {
            let this = this.clone();
            move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
                Self::settle(&this, bounds.size.width, window, cx);
            }
        };
        let rows = {
            let this = this.clone();
            list(self.list.clone(), move |ix, _, cx| this.update(cx, |this, cx| this.render_row(ix, cx)))
        };
        // Where the list is, is known once it is laid out.
        let stuck = move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            let (mut header, y) = this.update(cx, |this, cx| {
                let (file, y) = this.stuck()?;
                Some((this.render_header(file, "stuck", cx), y))
            })?;
            let room = size(AvailableSpace::Definite(bounds.size.width), AvailableSpace::MinContent);
            header.layout_as_root(room, window, cx);
            header.prepaint_at(bounds.origin + point(px(0.), y), window, cx);
            Some(header)
        };
        let paint_stuck =
            |_: Bounds<Pixels>, header: Option<AnyElement>, window: &mut Window, cx: &mut App| {
                if let Some(mut header) = header {
                    header.paint(window, cx);
                }
            };
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(canvas(settle, |_, _, _, _| ()).absolute().size_full())
            .child(rows.size_full())
            .child(canvas(stuck, paint_stuck).absolute().top_0().left_0().size_full())
            .vertical_scrollbar(&self.list)
    }
}

#[cfg(test)]
mod tests {
    use super::same_line;
    use crate::views::diff::from_patch;

    #[test]
    fn a_line_is_the_same_by_its_old_number_and_a_new_one_by_what_it_says() {
        let lines = |patch: &str| from_patch(patch).lines("a.ts");
        let before = lines("@@ -8,3 +8,4 @@\n a\n-b\n+B\n+c\n d\n");
        // Two lines more before them, and one that was added is another one.
        let after = lines("@@ -1 +1,3 @@\n x\n+y\n+z\n@@ -8,3 +10,4 @@\n a\n-b\n+B\n+C\n d\n");
        let found: Vec<_> = (0..before.len()).map(|line| same_line(&before, line, &after)).collect();
        assert_eq!(found, [Some(3), Some(4), None, None, Some(7)]);
        // What has the number now says something else.
        let new = |first: &str| lines(&format!("@@ -0,0 +1,3 @@\n+{first}\n+b\n+c\n"));
        let found: Vec<_> = (0..3).map(|line| same_line(&new("a"), line, &new("A"))).collect();
        assert_eq!(found, [None, Some(1), Some(2)]);
    }
}
