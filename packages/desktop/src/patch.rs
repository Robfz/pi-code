//! Unified patches of one file: what `components/diff/parse-patch.ts` says of them.

use crate::turns::FileCounts;

/// Lines of a text; a final line break doesn't begin another, and an empty text has none.
pub fn line_count(text: &str) -> usize {
    if text.is_empty() { 0 } else { text.strip_suffix('\n').unwrap_or(text).split('\n').count() }
}

/// The old and new lengths in a hunk's header. None when it isn't as it should be, which leaves the
/// hunk without an end.
fn hunk_lengths(header: &str) -> Option<(usize, usize)> {
    let (old, rest) = header.strip_prefix("@@ -")?.split_once(" +")?;
    let (new, _) = rest.split_once(" @@")?;
    let length = |range: &str| match range.split_once(',') {
        Some((_, length)) => length.parse().ok(),
        None => Some(1),
    };
    Some((length(old)?, length(new)?))
}

/// The lines in the patch's hunks. Outside them, `+++` and `---` are headers.
fn body(patch: &str) -> impl Iterator<Item = &str> {
    let mut left = (0, 0);
    patch.lines().filter(move |line| {
        if left == (0, 0) {
            if line.starts_with("@@") {
                left = hunk_lengths(line).unwrap_or((usize::MAX, usize::MAX));
            }
            return false;
        }
        let (old, new) = match line.as_bytes().first() {
            Some(b'+') => (0, 1),
            Some(b'-') => (1, 0),
            Some(b' ') | None => (1, 1),
            Some(b'\\') => return false,
            Some(_) => {
                left = (0, 0);
                return false;
            }
        };
        left = (left.0.saturating_sub(old), left.1.saturating_sub(new));
        true
    })
}

pub fn count_lines(patch: &str) -> FileCounts {
    body(patch).fold(FileCounts::default(), |counts, line| FileCounts {
        additions: counts.additions + usize::from(line.starts_with('+')),
        deletions: counts.deletions + usize::from(line.starts_with('-')),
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
}
