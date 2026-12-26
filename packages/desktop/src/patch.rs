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

/// The start and length of each side in a hunk's header, and what follows them. None when its lines can't be
/// numbered: no file has as many.
fn hunk_header(header: &str) -> Option<([(usize, usize); 2], &str)> {
    let (old, rest) = header.strip_prefix("@@ -")?.split_once(" +")?;
    let (new, scope) = rest.split_once(" @@")?;
    let number = |digits: &str| {
        digits.bytes().all(|byte| byte.is_ascii_digit()).then(|| digits.parse::<u32>().ok()).flatten()
    };
    let range = |range: &str| {
        let (start, length) = range.split_once(',').unwrap_or((range, "1"));
        let (start, length) = (number(start)?, number(length)?);
        start.checked_add(length.max(1)).map(|_| (start as usize, length as usize))
    };
    Some(([range(old)?, range(new)?], scope.trim()))
}

/// The hunks of a patch, each its header and its lines. What is outside them is left out: there, `+++`
/// and `---` are headers of the file. A hunk whose header can't be read goes on until a line that can't be
/// one of the file, as does one with fewer lines than its header says: that line can be the next header.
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
        let was_inside = left != (0, 0);
        if !was_inside || !(line.is_empty() || line.starts_with(['+', '-', ' '])) {
            left = (0, 0);
            in_file &= !line.starts_with("diff ");
            let Some(([old, new], scope)) = hunk_header(line) else {
                if was_inside || !line.starts_with("@@") {
                    return None;
                }
                in_file = true;
                left = (usize::MAX, usize::MAX);
                return Some(PatchLine::Hunk { starts: None, scope: "" });
            };
            in_file = true;
            left = (old.1, new.1);
            // A side without lines is numbered by the line before it.
            let first = |(start, length)| if length == 0 { start + 1 } else { start };
            return Some(PatchLine::Hunk { starts: Some((first(old), first(new))), scope });
        }
        let (old, new, line) = match line.as_bytes().first() {
            Some(b'+') => (0, 1, PatchLine::Added(&whole[1..])),
            Some(b'-') => (1, 0, PatchLine::Removed(&whole[1..])),
            Some(_) => (1, 1, PatchLine::Context(&whole[1..])),
            None => (1, 1, PatchLine::Context(line)),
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

    #[test]
    fn numbers_that_no_file_has_make_no_header() {
        let header = |line: &str| match patch_lines(line).next() {
            Some(PatchLine::Hunk { starts, .. }) => starts,
            other => panic!("{other:?}"),
        };
        assert_eq!(header("@@ -4294967290,5 +1 @@"), Some((4294967290, 1)));
        for numbers in [
            "-4294967297 +1",
            "-18446744073709551615 +1",
            "-1 +4294967290,6",
            "-1,18446744073709551615 +1",
            "-4294967295,0 +1",
            "-+1 +1",
            "-1, +1",
        ] {
            assert_eq!(header(&format!("@@ {numbers} @@")), None, "{numbers}");
        }
    }

    #[test]
    fn a_header_begins_the_next_hunk_where_no_line_of_the_file_can_be() {
        use PatchLine::*;
        let next = [Hunk { starts: Some((9, 9)), scope: "fn f()" }, Added("b")];
        for header in ["@@ nonsense", "@@ -1,99 +1,99 @@", "@@ -99999999999 +1 @@"] {
            let patch = format!("{header}\n+@@ -5 +5 @@\n @@ -6 +6 @@\n@@ -8,0 +9 @@ fn f()\n+b\n+c\n");
            let lines: Vec<_> = patch_lines(&patch).skip(1).collect();
            assert_eq!(lines[..2], [Added("@@ -5 +5 @@"), Context("@@ -6 +6 @@")], "{header}");
            assert_eq!(lines[2..], next, "{header}");
        }
        // What is no header ends the hunk, as does another file.
        let count = |patch: &str| patch_lines(patch).count();
        assert_eq!(count("@@ -1,9 +1,9 @@\n+a\n@@ nonsense\n+b\n"), 2);
        assert_eq!(count("@@ -1,9 +1,9 @@\n+a\ndiff --git a/x b/x\n\\ No newline\n+b\n"), 2);
    }
}
