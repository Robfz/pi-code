//! A patch as `Lines`: numbers and signs beside the lines, strips where some are left out, and the part
//! of a line that changed.

use std::ops::Range;

use gpui_kit::SharedString;
use pi_code_client::patch::{PatchLine, patch_lines};

use super::lines::{Change, Diff, Lines, Mark, Strip};
use crate::tools::plural;

/// Longer lines aren't compared, in bytes.
const MAX_COMPARED: usize = 1000;

/// The lines of a diff without their signs, and what is beside them: `Lines`, before a view needs them. It
/// can be made on another thread, as a large patch should be.
#[derive(Default)]
pub struct DiffText {
    pub text: String,
    pub diff: Diff,
}

impl DiffText {
    /// As a diff of the file at `path`.
    pub fn lines(self, path: &str) -> Lines {
        Lines::diff(self.text, self.diff, path)
    }
}

/// The change that `patch` makes to a file.
pub fn from_patch(patch: &str) -> DiffText {
    from_lines(patch_lines(patch))
}

/// The change that the lines of a patch make to a file.
pub fn from_lines<'a>(lines: impl Iterator<Item = PatchLine<'a>>) -> DiffText {
    let mut text = String::new();
    let mut diff = Diff::default();
    // The numbers of the next line, unless the hunk doesn't say.
    let mut next = Some((1, 1));
    // The lines removed and added since the last one that stays.
    let mut run = Run::default();
    for line in lines {
        let (change, line) = match line {
            PatchLine::Hunk { starts, scope } => {
                run.compare(&mut diff);
                let hidden = next.zip(starts).map_or(0, |(next, starts)| starts.0.saturating_sub(next.0));
                let words = (hidden > 0).then(|| plural(hidden, "unchanged line", "unchanged lines"));
                let scope = (!scope.is_empty()).then(|| scope.to_owned());
                if hidden > 0 || !diff.hunks.is_empty() {
                    let label = words.into_iter().chain(scope).collect::<Vec<_>>().join(" · ");
                    diff.strips.push(Strip { line: diff.marks.len(), label: label.into(), hidden });
                }
                diff.hunks.push(diff.marks.len());
                next = starts;
                continue;
            }
            PatchLine::NoNewline => {
                diff.strips.push(note(diff.marks.len(), "No newline at end of file"));
                continue;
            }
            PatchLine::Context(line) => (None, line),
            PatchLine::Added(line) => (Some(Change::Added), line),
            PatchLine::Removed(line) => (Some(Change::Removed), line),
        };
        let (is_old, is_new) = (change != Some(Change::Added), change != Some(Change::Removed));
        let numbers =
            [next.filter(|_| is_old).map(|next| next.0), next.filter(|_| is_new).map(|next| next.1)];
        next = next.map(|(old, new)| (old + usize::from(is_old), new + usize::from(is_new)));
        match change {
            None => run.compare(&mut diff),
            Some(Change::Added) => run.added.push((diff.marks.len(), line)),
            Some(Change::Removed) => run.removed.push((diff.marks.len(), line)),
        }
        diff.marks.push(Mark { numbers, change, emphasis: None });
        text.push_str(line.trim_end_matches('\r'));
        text.push('\n');
    }
    run.compare(&mut diff);
    text.pop();
    DiffText { text, diff }
}

/// A strip that stands for no lines.
fn note(line: usize, label: impl Into<SharedString>) -> Strip {
    Strip { line, label: label.into(), hidden: 0 }
}

/// A file written whole: every line is new.
pub fn from_content(content: &str) -> DiffText {
    let text = content.lines().collect::<Vec<_>>().join("\n");
    let count = text.split('\n').count();
    let mark =
        |number| Mark { numbers: [None, Some(number)], change: Some(Change::Added), ..Default::default() };
    let diff = Diff { marks: (1..=count).map(mark).collect(), hunks: vec![0], strips: Vec::new() };
    DiffText { text, diff }
}

/// Lines removed and added in the same place, with where they are in the diff.
#[derive(Default)]
struct Run<'a> {
    removed: Vec<(usize, &'a str)>,
    added: Vec<(usize, &'a str)>,
}

impl Run<'_> {
    /// Marks what changed of each line, when as many were added as removed, and starts over. That only the
    /// line breaks did is said above them, as they don't show.
    fn compare(&mut self, diff: &mut Diff) {
        if self.removed.len() == self.added.len() {
            let mut breaks = None;
            for ((old_ix, old), (new_ix, new)) in self.removed.iter().zip(&self.added) {
                let [old_line, new_line] = [old, new].map(|line| line.trim_end_matches('\r'));
                if let Some([old, new]) = changed_part(old_line, new_line) {
                    diff.marks[*old_ix].emphasis = Some(old).filter(|part| !part.is_empty());
                    diff.marks[*new_ix].emphasis = Some(new).filter(|part| !part.is_empty());
                }
                if old != new && old_line == new_line {
                    breaks = Some(if old.ends_with('\r') { "CRLF → LF" } else { "LF → CRLF" });
                }
            }
            if let Some((breaks, (first, _))) = breaks.zip(self.removed.first()) {
                let place = diff.strips.partition_point(|strip| strip.line <= *first);
                diff.strips.insert(place, note(*first, format!("Line breaks changed · {breaks}")));
            }
        }
        self.removed.clear();
        self.added.clear();
    }
}

/// What differs of two lines: all but what they start and end with in common. None when that is only
/// space, as the lines have nothing to do with each other then.
fn changed_part(old: &str, new: &str) -> Option<[Range<usize>; 2]> {
    if [old, new].iter().any(|line| line.trim().is_empty() || line.len() >= MAX_COMPARED) {
        return None;
    }
    let same = |(a, b): &(char, char)| a == b;
    let start: usize = old.chars().zip(new.chars()).take_while(same).map(|(c, _)| c.len_utf8()).sum();
    let (old_rest, new_rest) = (&old[start..], &new[start..]);
    let ends = old_rest.chars().rev().zip(new_rest.chars().rev());
    let end: usize = ends.take_while(same).map(|(c, _)| c.len_utf8()).sum();
    let in_common = [&old[..start], &old[old.len() - end..]];
    let is_related = in_common.iter().any(|part| !part.trim().is_empty());
    is_related.then(|| [start..old.len() - end, start..new.len() - end])
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATCH: &str = "--- a.ts\n+++ a.ts\n@@ -3,2 +3,3 @@ function a()\n one\n-let two = 2;\n+let two = 3;\n\
                         +more\n@@ -10,2 +11,2 @@\n-  ten(1);\n+  ten(2);\n last\n\\ No newline at end of file\n";

    /// The strips, without how many lines each stands for.
    fn labels(patch: &str) -> Vec<(usize, SharedString)> {
        let strips = from_patch(patch).diff.strips;
        strips.into_iter().map(|strip| (strip.line, strip.label)).collect()
    }

    #[test]
    fn a_patch_becomes_its_lines_and_what_is_beside_them() {
        let DiffText { text, diff } = from_patch(PATCH);
        assert_eq!(text, "one\nlet two = 2;\nlet two = 3;\nmore\n  ten(1);\n  ten(2);\nlast");
        let numbers: Vec<_> = diff.marks.iter().map(|mark| mark.numbers).collect();
        let expected = [
            [Some(3), Some(3)],
            [Some(4), None],
            [None, Some(4)],
            [None, Some(5)],
            [Some(10), None],
            [None, Some(11)],
            [Some(11), Some(12)],
        ];
        assert_eq!(numbers, expected);
        assert_eq!(diff.hunks, [0, 4]);
        let strips = [
            (0, "2 unchanged lines · function a()".into()),
            (4, "5 unchanged lines".into()),
            (7, "No newline at end of file".into()),
        ];
        assert_eq!(labels(PATCH), strips);
        assert_eq!(diff.strips.iter().map(|strip| strip.hidden).collect::<Vec<_>>(), [2, 5, 0]);
    }

    #[test]
    fn what_changed_of_a_line_is_marked_where_as_many_were_added_as_removed() {
        let diff = from_patch(PATCH).diff;
        let parts: Vec<_> = diff.marks.iter().map(|mark| mark.emphasis.clone()).collect();
        assert_eq!(parts, [None, None, None, None, Some(6..7), Some(6..7), None]);
        assert_eq!(changed_part("let a = é;", "let a = è1;"), Some([8..10, 8..11]));
        assert_eq!(changed_part("a(b)", "a(b, c)"), Some([3..3, 3..6]));
        assert_eq!(changed_part("  one", "  two"), None, "only space in common");
        assert_eq!(changed_part("", "a"), None);
        assert_eq!(changed_part(&"a".repeat(1000), "a"), None);
    }

    #[test]
    fn that_only_line_breaks_changed_is_said() {
        let patch = "@@ -3,3 +3,3 @@\n-a\r\n-b\r\n+a\n+b\n c\n";
        assert_eq!(
            labels(patch),
            [(0, "2 unchanged lines".into()), (0, "Line breaks changed · CRLF → LF".into()),]
        );
        assert_eq!(from_patch(patch).text, "a\nb\na\nb\nc");
        assert_eq!(
            labels("@@ -1,2 +1,2 @@\n c\n-a\n+a\r\n"),
            [(1, "Line breaks changed · LF → CRLF".into())]
        );
        // In a file that has them all through, they are no change.
        assert_eq!(labels("@@ -1,2 +1,2 @@\r\n c\r\n-a\r\n+b\r\n"), []);
    }

    #[test]
    fn a_hunk_that_starts_the_file_has_no_strip() {
        assert_eq!(labels("@@ -1 +1 @@\n-a\n+b\n"), []);
        let diff = from_patch("@@ -0,0 +1,2 @@\n+a\n+b\n").diff;
        assert_eq!((diff.marks.len(), diff.strips.len()), (2, 0));
        assert_eq!(from_patch("@@ nonsense\n+a\n").diff.marks[0].numbers, [None, None]);
        assert_eq!(from_patch("Binary files differ\n").lines("a").len(), 0);
    }

    #[test]
    fn a_file_written_is_all_new() {
        let DiffText { text, diff } = from_content("a\r\n\nb\n");
        assert_eq!(text, "a\n\nb");
        assert_eq!(diff.marks[2].numbers, [None, Some(3)]);
    }
}
