//! The tree of a session as rows, without UI: a port of the web's `features/tree/tree-model.ts`, without its
//! labels. A row is a user or assistant message, a compaction or the summary of a branch. The rest, such as
//! calls and their results, has none: what follows it hangs from the nearest row above.
//!
//! A chain of rows stays in one column, and what hangs from a branch point starts one column to its right. A
//! session can be one chain of tens of thousands of entries, or as many branches in each other, so nothing here
//! calls itself or has a list per row.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::sync::Arc;

use crate::format;
use crate::protocol::{Entry, EntryBody, Message};
use crate::refs::is_space;
use crate::user_message::UserMessage;

/// The longest text of a row, in UTF-16 units.
const PREVIEW: usize = 200;
/// How much of a text is read for it: a long one costs no more than a short one.
const READ: usize = PREVIEW * 4;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RowKind {
    User,
    Assistant,
    Compaction,
    BranchSummary,
}

/// How the first row of a branch is joined to the line that its branch point's branches hang from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Elbow {
    /// ┌, of the first of several roots, which has nothing above it.
    First,
    /// ├
    Mid,
    /// └
    Last,
}

pub struct Row {
    entry: Arc<Entry>,
    pub kind: RowKind,
    /// How many columns of lines are to its left (`SessionTree::lines`).
    pub depth: usize,
    /// Of the first row of a branch.
    pub elbow: Option<Elbow>,
    /// Whether it goes on from the row above it in its column.
    pub links_up: bool,
    /// How many rows hang from it.
    pub children: usize,
    /// Whether it is on the way to the session's leaf.
    pub on_path: bool,
    /// The branch it is in. None in the trunk.
    branch: Option<usize>,
    /// The first row after it that doesn't hang from it, by however many others.
    end: usize,
    text: OnceCell<Box<str>>,
}

impl Row {
    pub fn id(&self) -> &str {
        &self.entry.id
    }

    /// When its entry was made, in epoch ms.
    pub fn at(&self) -> i64 {
        self.entry.at
    }

    /// Whether more than one row hangs from it. Only then can they be hidden.
    pub fn is_branch_point(&self) -> bool {
        self.children > 1
    }

    /// The start of what the entry says, in one line. It can be anyone's text. Made when it is first asked for,
    /// as only the rows in sight are.
    pub fn text(&self) -> &str {
        self.text.get_or_init(|| text_of(&self.entry).into())
    }
}

struct Branch {
    /// The row it hangs from. None for one of several roots.
    from: Option<usize>,
    /// Whether other branches of the same row come after it.
    goes_on: bool,
}

#[derive(Default)]
pub struct SessionTree {
    rows: Vec<Row>,
    branches: Vec<Branch>,
    current: Option<usize>,
}

impl SessionTree {
    /// The tree of the entries, given in the order they were made. One whose parent is missing is a root.
    pub fn new(entries: &[Arc<Entry>], leaf: Option<&str>) -> Self {
        let places: HashMap<&str, usize> =
            entries.iter().enumerate().map(|(ix, entry)| (entry.id.as_str(), ix)).collect();
        let parent = |ix: usize| places.get(entries[ix].parent_id.as_deref()?).copied();

        // The first child of each entry, then of none, and the next sibling of each.
        let mut first = vec![None; entries.len() + 1];
        let mut next = vec![None; entries.len()];
        for ix in (0..entries.len()).rev() {
            next[ix] = first[parent(ix).unwrap_or(entries.len())].replace(ix);
        }

        let mut rows: Vec<Row> = Vec::new();
        // The row above each row, and the row of each entry, or else the nearest above it.
        let mut above: Vec<Option<usize>> = Vec::new();
        let mut row_of: Vec<Option<usize>> = vec![None; entries.len()];
        let mut ahead: Vec<usize> = first[entries.len()].into_iter().collect();
        while let Some(ix) = ahead.pop() {
            let from = parent(ix).and_then(|parent| row_of[parent]);
            row_of[ix] = from;
            if let Some(kind) = kind_of(&entries[ix]) {
                row_of[ix] = Some(rows.len());
                above.push(from);
                if let Some(from) = from {
                    rows[from].children += 1;
                }
                rows.push(Row {
                    entry: entries[ix].clone(),
                    kind,
                    depth: 0,
                    elbow: None,
                    links_up: false,
                    children: 0,
                    on_path: false,
                    branch: None,
                    end: rows.len() + 1,
                    text: OnceCell::new(),
                });
            }
            ahead.extend(next[ix]);
            ahead.extend(first[ix]);
        }

        let current = leaf.and_then(|leaf| row_of[*places.get(leaf)?]);
        let mut on_path = current;
        while let Some(ix) = on_path {
            rows[ix].on_path = true;
            on_path = above[ix];
        }
        for ix in (0..rows.len()).rev() {
            if let Some(from) = above[ix] {
                rows[from].end = rows[from].end.max(rows[ix].end);
            }
        }
        let branches = place(&mut rows, &above);
        Self { rows, branches, current }
    }

    /// All rows, in the order they are shown.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// The row that stands for the session's leaf: its own, or else the nearest above it.
    pub fn current(&self) -> Option<usize> {
        self.current
    }

    /// The rows that are left when those that hang from the collapsed branch points are hidden.
    pub fn shown(&self, is_collapsed: impl Fn(&str) -> bool) -> Vec<usize> {
        let mut shown = Vec::new();
        let mut ix = 0;
        while let Some(row) = self.rows.get(ix) {
            shown.push(ix);
            ix = if row.is_branch_point() && is_collapsed(row.id()) { row.end } else { ix + 1 };
        }
        shown
    }

    /// The branch point that the row's branch hangs from.
    pub fn branch_point(&self, row: usize) -> Option<usize> {
        self.branches[self.rows[row].branch?].from
    }

    /// The columns to the left of the row, from the nearest one out: whether a line crosses the whole row there, as
    /// more branches come below. There are `Row::depth` of them.
    pub fn lines(&self, row: usize) -> impl Iterator<Item = bool> {
        let branch_of = |row: usize| self.rows[row].branch.map(|branch| &self.branches[branch]);
        std::iter::successors(branch_of(row), move |branch| branch_of(branch.from?))
            .map(|branch| branch.goes_on)
    }
}

/// Gives the rows their columns, and returns the branches they are in. `above` has the row that each hangs from.
fn place(rows: &mut [Row], above: &[Option<usize>]) -> Vec<Branch> {
    let mut branches = Vec::new();
    let roots = above.iter().filter(|from| from.is_none()).count();
    // How many of those that hang from each row were placed, and how many roots.
    let mut placed = vec![0; rows.len()];
    let mut placed_roots = 0;
    for ix in 0..rows.len() {
        let from = above[ix];
        let siblings = from.map_or(roots, |from| rows[from].children);
        let nth = from.map_or(&mut placed_roots, |from| &mut placed[from]);
        *nth += 1;
        let depth = from.map_or(0, |from| rows[from].depth);
        if siblings > 1 {
            rows[ix].elbow = Some(match *nth {
                nth if nth == siblings => Elbow::Last,
                1 if from.is_none() => Elbow::First,
                _ => Elbow::Mid,
            });
            rows[ix].depth = depth + 1;
            rows[ix].branch = Some(branches.len());
            branches.push(Branch { from, goes_on: *nth < siblings });
        } else if let Some(from) = from {
            rows[ix].depth = depth;
            rows[ix].branch = rows[from].branch;
            rows[ix].links_up = true;
        }
    }
    branches
}

/// None for an entry without a row.
fn kind_of(entry: &Entry) -> Option<RowKind> {
    match &entry.body {
        EntryBody::Message { message: Message::User { .. } } => Some(RowKind::User),
        EntryBody::Message { message: Message::Assistant(message) } => {
            let says = message.error_message.as_ref().is_some_and(|error| !error.is_empty())
                || message.stop_reason.as_deref() == Some("aborted")
                || !is_blank(&message.content.text());
            says.then_some(RowKind::Assistant)
        }
        EntryBody::Compaction { .. } => Some(RowKind::Compaction),
        EntryBody::BranchSummary { .. } => Some(RowKind::BranchSummary),
        _ => None,
    }
}

fn text_of(entry: &Entry) -> String {
    match &entry.body {
        EntryBody::Message { message: Message::User { content, .. } } => preview(&typed(&content.text())),
        EntryBody::Message { message: Message::Assistant(message) } => {
            let text = preview(&message.content.text());
            match message.error_message.as_deref() {
                _ if !text.is_empty() => text,
                None | Some("") => "Stopped".into(),
                Some(error) => preview(&format!("Error: {error}")),
            }
        }
        EntryBody::Compaction { tokens_before, .. } => {
            format!("Context compacted ({} tokens)", format::tokens(*tokens_before))
        }
        EntryBody::BranchSummary { summary } => {
            Some(preview(summary)).filter(|text| !text.is_empty()).unwrap_or_else(|| "Branch summary".into())
        }
        _ => String::new(),
    }
}

/// What stands for a user message: its pull request, else its skill's command, else what was typed, else the names
/// of its files.
fn typed(text: &str) -> String {
    let message = UserMessage::split(text);
    let args = message.body.trim_matches(is_space);
    if let Some(pr) = message.prs.first() {
        format!("(PR {})", pr.label())
    } else if let Some(skill) = &message.skill {
        format!("/skill:{} {args}", skill.name)
    } else if !args.is_empty() {
        message.body.to_owned()
    } else if !message.files.is_empty() {
        let names: Vec<_> = message.files.iter().map(|file| base_name(&file.name)).collect();
        format!("(file: {})", names.join(", "))
    } else {
        "(image)".into()
    }
}

fn base_name(path: &str) -> &str {
    match path.trim_end_matches('/').rsplit('/').next() {
        None | Some("") => "/",
        Some(name) => name,
    }
}

/// The start of the text with at most so many UTF-16 units.
fn start(text: &str, units: usize) -> &str {
    let mut left = units;
    let is_past = |c: char| match left.checked_sub(c.len_utf16()) {
        Some(rest) => {
            left = rest;
            false
        }
        None => true,
    };
    text.find(is_past).map_or(text, |end| &text[..end])
}

/// The start of the text in one line: at most `PREVIEW` of it, and an ellipsis if there is more.
fn preview(text: &str) -> String {
    let read = start(text, READ);
    let words: Vec<&str> = read.split(is_space).filter(|word| !word.is_empty()).collect();
    let line = words.join(" ");
    let kept = start(&line, PREVIEW);
    if kept.len() == line.len() && read.len() == text.len() {
        return line;
    }
    format!("{}…", kept.trim_end_matches(is_space))
}

/// Whether its preview is empty.
fn is_blank(text: &str) -> bool {
    text.chars().all(is_space) && start(text, READ).len() == text.len()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn entry(id: usize, parent: Option<usize>, message: Value) -> Arc<Entry> {
        let parent = parent.map(|parent| parent.to_string());
        let entry =
            json!({ "type": "message", "id": id.to_string(), "parentId": parent, "message": message });
        serde_json::from_value(entry).unwrap()
    }

    fn user(id: usize, parent: Option<usize>) -> Arc<Entry> {
        entry(id, parent, json!({ "role": "user", "content": format!("Question {id}") }))
    }

    #[test]
    fn a_chain_of_any_length_is_one_column() {
        let entries: Vec<_> = (0..100_000).map(|ix: usize| user(ix, ix.checked_sub(1))).collect();
        let tree = SessionTree::new(&entries, Some("99999"));
        let rows = tree.rows();
        assert_eq!((rows.len(), tree.current()), (100_000, Some(99_999)));
        assert!(rows.iter().all(|row| row.depth == 0 && row.on_path && row.elbow.is_none()));
        assert_eq!(tree.shown(|_| true).len(), 100_000, "there is nothing to collapse");
    }

    #[test]
    fn branches_can_be_in_each_other_to_any_depth() {
        // Each even entry has the next two for branches.
        let entries: Vec<_> =
            (0..100_001).map(|ix: usize| user(ix, ix.checked_sub(1).map(|ix| ix / 2 * 2))).collect();
        let tree = SessionTree::new(&entries, Some("100000"));
        let deepest = tree.rows().iter().map(|row| row.depth).max();
        assert_eq!((tree.rows().len(), deepest), (100_001, Some(50_000)));
        let last = tree.rows().iter().position(|row| row.id() == "100000").unwrap();
        assert_eq!(tree.lines(last).count(), 50_000);
        assert_eq!(tree.branch_point(last).map(|ix| tree.rows()[ix].id()), Some("99998"));
        assert_eq!(tree.shown(|id| id == "0"), [0]);
    }

    #[test]
    fn entries_in_a_circle_are_left_out() {
        let entries = [user(0, Some(1)), user(1, Some(0)), user(2, Some(2)), user(3, None)];
        let tree = SessionTree::new(&entries, Some("1"));
        let ids: Vec<_> = tree.rows().iter().map(Row::id).collect();
        assert_eq!((ids, tree.current()), (vec!["3"], None));
    }

    #[test]
    fn a_text_is_one_line_of_bounded_length() {
        assert_eq!(preview(" a \n\t b\u{feff}c\r\n"), "a b c");
        let long = preview(&format!("first   line\n\nsecond {}", "word ".repeat(5000)));
        assert!(long.starts_with("first line second word word") && long.ends_with('…'), "{long}");
        assert_eq!(long.encode_utf16().count(), PREVIEW + 1);
        // A character is kept whole.
        assert_eq!(preview(&"😀".repeat(101)), format!("{}…", "😀".repeat(100)));
        assert_eq!(preview(&format!("a{}", "😀".repeat(100))), format!("a{}…", "😀".repeat(99)));
        assert_eq!(preview(&" ".repeat(801)), "…");
        assert!(is_blank(&" ".repeat(800)) && !is_blank(&" ".repeat(801)) && !is_blank(" a"));
    }
}
