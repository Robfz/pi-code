//! Unified patches of one file: what `components/diff/parse-patch.ts` says of them.

use crate::turns::FileCounts;

/// Lines of a text; a final line break doesn't begin another, and an empty text has none.
pub fn line_count(text: &str) -> usize {
    if text.is_empty() { 0 } else { text.strip_suffix('\n').unwrap_or(text).split('\n').count() }
}

/// A line of a patch, without its sign. One of a file with the line breaks of Windows ends with `\r`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PatchLine<'a> {
    /// The header of a hunk: the numbers of its first line on both sides, unless it isn't as it should
    /// be, and what git says the hunk is in.
    Hunk {
        starts: Option<(usize, usize)>,
        scope: &'a str,
    },
    Context(&'a str),
    Added(&'a str),
    Removed(&'a str),
    /// The line before has no line break after it.
    NoNewline,
}

/// The start and length of each side in a hunk's header, and what follows them.
fn hunk_header(header: &str) -> Option<([(usize, usize); 2], &str)> {
    let (old, rest) = header.strip_prefix("@@ -")?.split_once(" +")?;
    let (new, scope) = rest.split_once(" @@")?;
    let range = |range: &str| match range.split_once(',') {
        Some((start, length)) => Some((start.parse().ok()?, length.parse().ok()?)),
        None => Some((range.parse().ok()?, 1)),
    };
    Some(([range(old)?, range(new)?], scope.trim()))
}

/// The hunks of a patch, each its header and its lines. What is outside them is left out: there, `+++`
/// and `---` are headers of the file. A hunk whose header can't be read has no end.
pub fn patch_lines(patch: &str) -> impl Iterator<Item = PatchLine<'_>> {
    let mut left = (0, 0);
    let mut in_file = false;
    let patch = patch.strip_suffix('\n').unwrap_or(patch);
    patch.split('\n').filter_map(move |whole| {
        // A line of the file keeps the end that it has there.
        let line = whole.strip_suffix('\r').unwrap_or(whole);
        if line.starts_with('\\') {
            return in_file.then_some(PatchLine::NoNewline);
        }
        if left == (0, 0) {
            in_file &= !line.starts_with("diff ");
            if !line.starts_with("@@") {
                return None;
            }
            in_file = true;
            let Some(([old, new], scope)) = hunk_header(line) else {
                left = (usize::MAX, usize::MAX);
                return Some(PatchLine::Hunk { starts: None, scope: "" });
            };
            left = (old.1, new.1);
            // A side without lines is numbered by the line before it.
            let first = |(start, length)| if length == 0 { start + 1 } else { start };
            return Some(PatchLine::Hunk { starts: Some((first(old), first(new))), scope });
        }
        let (old, new, line) = match line.as_bytes().first() {
            Some(b'+') => (0, 1, PatchLine::Added(&whole[1..])),
            Some(b'-') => (1, 0, PatchLine::Removed(&whole[1..])),
            Some(b' ') => (1, 1, PatchLine::Context(&whole[1..])),
            None => (1, 1, PatchLine::Context(line)),
            Some(_) => {
                left = (0, 0);
                return None;
            }
        };
        left = (left.0.saturating_sub(old), left.1.saturating_sub(new));
        Some(line)
    })
}

pub fn count_lines(patch: &str) -> FileCounts {
    patch_lines(patch).fold(FileCounts::default(), |counts, line| FileCounts {
        additions: counts.additions + usize::from(matches!(line, PatchLine::Added(_))),
        deletions: counts.deletions + usize::from(matches!(line, PatchLine::Removed(_))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_counted_as_an_editor_does() {
        assert_eq!(["", "a", "a\n", "a\n\n", "a\nb"].map(line_count), [0, 1, 1, 2, 2]);
    }

    #[test]
    fn changed_lines_are_counted_within_hunks() {
        let patch = "--- a/x\n+++ b/x\n@@ -1,3 +1,3 @@ fn\n a\n--- b\n+++ c\n\n@@ -9 +9,2 @@\n-x\n+y\n+z\n\\ No newline at end of file\n";
        assert_eq!(count_lines(patch), FileCounts { additions: 3, deletions: 2 });
        assert_eq!(count_lines("@@ nonsense\n+a\n-b\n+c\n"), FileCounts { additions: 2, deletions: 1 });
        assert_eq!(count_lines("--- a\n+++ b\n"), FileCounts::default());
    }
    #[test]
    fn hunks_have_their_places_and_lines() {
        use PatchLine::*;
        let patch = "diff --git a/x b/x\nindex 1..2\n--- a/x\n+++ b/x\n@@ -1,2 +1 @@\n--- a rule\n kept\n\
                     @@ -10,0 +10,2 @@ fn f() {\n+a\n+\n\\ No newline at end of file\nnoise\n";
        let lines: Vec<_> = patch_lines(patch).collect();
        let hunk = |starts, scope| Hunk { starts: Some(starts), scope };
        let first = [hunk((1, 1), ""), Removed("-- a rule"), Context("kept")];
        assert_eq!(lines[..3], first);
        assert_eq!(lines[3..], [hunk((11, 10), "fn f() {"), Added("a"), Added(""), NoNewline]);
        assert_eq!(patch_lines("--- a\n+++ b\n\\ No newline\n").count(), 0);
        let nonsense: Vec<_> = patch_lines("@@ nonsense\n+a\n").collect();
        assert_eq!(nonsense, [Hunk { starts: None, scope: "" }, Added("a")]);
    }
}
