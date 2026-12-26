//! Where the lines of a file went when it changed, for what is read to stay in place.

use std::cmp::Reverse;

use crate::views::lines::Lines;

/// How many lines are compared, from each on, to tell those that say the same apart.
const CONTEXT: usize = 8;

/// The lines of a file before and after a change: the same ones at its start and at its end, with what
/// changed in between.
pub struct Moves<'a> {
    before: &'a Lines,
    after: &'a Lines,
    /// How many are the same at the start, and at the end.
    start: usize,
    end: usize,
}

impl<'a> Moves<'a> {
    pub fn new(before: &'a Lines, after: &'a Lines) -> Self {
        let (old, new) = (before.len(), after.len());
        let start = (0..old.min(new)).take_while(|line| before.line(*line) == after.line(*line)).count();
        let is_same = |back: &usize| before.line(old - back) == after.line(new - back);
        let end = (1..=old.min(new) - start).take_while(is_same).count();
        Self { before, after, start, end }
    }

    /// Where a line is. One within what changed is where most of what followed it is, or else where it was.
    pub fn line(&self, line: usize) -> usize {
        let (old, new) = (self.before.len(), self.after.len());
        // Lines pressed on before the file became shorter can be past its end when they are released.
        let line = line.min(old - 1);
        if line < self.start {
            return line;
        }
        if line >= old - self.end {
            return new - (old - line);
        }
        let changed = self.start..new - self.end;
        let alike = |other: usize| {
            let ahead = (0..CONTEXT).take_while(|ahead| line + ahead < old && other + ahead < new);
            ahead.take_while(|ahead| self.before.line(line + ahead) == self.after.line(other + ahead)).count()
        };
        let found = changed.clone().map(|other| (alike(other), other)).filter(|(alike, _)| *alike > 0);
        let closest = found.max_by_key(|(alike, other)| (*alike, Reverse(other.abs_diff(line))));
        closest.map_or(line.min(changed.end), |(_, other)| other).min(new - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where each line of `before` is in `after`. A letter is a line.
    fn moved(before: &str, after: &str) -> Vec<usize> {
        let lines =
            |text: &str| Lines::plain(text.split("").collect::<Vec<_>>().join("\n").trim().to_owned());
        let (before, after) = (lines(before), lines(after));
        let moves = Moves::new(&before, &after);
        (0..before.len()).map(|line| moves.line(line)).collect()
    }

    #[test]
    fn lines_move_with_what_is_added_and_removed_above_them() {
        assert_eq!(moved("abcd", "abcd"), [0, 1, 2, 3]);
        assert_eq!(moved("abcd", "xyabcd"), [2, 3, 4, 5]);
        assert_eq!(moved("abcd", "cd"), [0, 0, 0, 1]);
        assert_eq!(moved("abcd", "abXcd"), [0, 1, 3, 4]);
        assert_eq!(moved("aaaa", "aaaaa"), [0, 1, 2, 3]);
    }

    #[test]
    fn a_line_between_changes_is_found_by_what_follows_it() {
        assert_eq!(moved("1abcd2", "xyabcdz"), [0, 2, 3, 4, 5, 5]);
        // Of the two that say the same, the one followed by the same.
        assert_eq!(moved("1}a}b2", "xx}a}b9"), [0, 2, 3, 4, 5, 5]);
    }

    #[test]
    fn a_line_that_is_gone_is_where_it_was() {
        assert_eq!(moved("abc", "aXc"), [0, 1, 2]);
        assert_eq!(moved("abcdef", "x"), [0; 6]);
        assert_eq!(moved("abc", ""), [0; 3]);
        assert_eq!(moved("", "abc"), [0]);
    }

    #[test]
    fn a_line_past_the_end_goes_with_the_last_one() {
        let (before, after) = (Lines::plain("a\nb"), Lines::plain("x\na\nb"));
        assert_eq!(Moves::new(&before, &after).line(40), 2);
    }

    #[test]
    fn every_line_has_a_place_whatever_changed() {
        let mut seed = 3_u64;
        let mut random = |below: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % below
        };
        for _ in 0..5_000 {
            let mut text = || -> String {
                let pieces = ["a", "b", "\n", "\n", "}", "é", "\r"];
                (0..random(20)).map(|_| pieces[random(7) as usize]).collect()
            };
            let (before, after) = (Lines::plain(text()), Lines::plain(text()));
            let moves = Moves::new(&before, &after);
            assert!((0..before.len() + 3).all(|line| moves.line(line) < after.len()));
            let same = Moves::new(&before, &before);
            assert!((0..before.len()).all(|line| same.line(line) == line));
        }
    }
}
