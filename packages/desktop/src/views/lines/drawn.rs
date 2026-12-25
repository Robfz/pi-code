//! A line as it is drawn: with its tabs as spaces, and with escapes for what doesn't show.

use std::borrow::Cow;
use std::ops::Range;

use crate::visible;

const TAB: usize = 4;

pub fn expand(line: &str) -> Cow<'_, str> {
    if visible::is_plain(line) {
        return Cow::Borrowed(line);
    }
    let mut expanded = String::with_capacity(line.len() + 16);
    let mut column = 0;
    for (_, c, is_escaped) in visible::places(line) {
        let start = expanded.len();
        match c {
            '\t' => expanded.extend(std::iter::repeat_n(' ', TAB - column % TAB)),
            _ if is_escaped => expanded.push_str(&visible::escape(c)),
            _ => expanded.push(c),
        }
        column += if c == '\t' || is_escaped { expanded.len() - start } else { 1 };
    }
    Cow::Owned(expanded)
}

/// The places in the line before each character, and at its end: in it, and as it is drawn.
fn places(line: &str) -> impl Iterator<Item = (usize, usize)> {
    let (mut drawn, mut column) = (0, 0);
    let chars = visible::places(line).map(|(at, c, is_escaped)| (at, Some((c, is_escaped))));
    chars.chain([(line.len(), None)]).map(move |(at, c)| {
        let place = (at, drawn);
        let (length, width) = match c {
            Some(('\t', _)) => (TAB - column % TAB, TAB - column % TAB),
            Some((c, true)) => (visible::escape(c).len(), visible::escape(c).len()),
            Some((c, false)) => (c.len_utf8(), 1),
            None => (0, 0),
        };
        drawn += length;
        column += width;
        place
    })
}

/// A line that wraps and isn't drawn as it is, found once: each of its rows needs a part, and it can have
/// thousands.
pub struct Expanded {
    drawn: String,
    places: Vec<(u32, u32)>,
}

impl Expanded {
    pub fn new(line: &str) -> Self {
        Self {
            drawn: expand(line).into_owned(),
            places: places(line).map(|(at, drawn)| (at as u32, drawn as u32)).collect(),
        }
    }
}

/// A line of the text, to find what is drawn of it and where.
pub enum LineText<'a> {
    /// Drawn as it is.
    Plain(&'a str),
    /// Short enough to be read each time.
    Short(&'a str),
    Long(&'a Expanded),
}

impl LineText<'_> {
    /// The part `range` of it as it is drawn.
    pub fn part(&self, range: Range<usize>) -> String {
        match self {
            Self::Plain(line) => line[range].to_owned(),
            Self::Short(line) => expand(line)[range].to_owned(),
            Self::Long(line) => line.drawn[range].to_owned(),
        }
    }

    /// The place in the line as it is drawn of the place `at` in it.
    pub fn to_drawn(&self, at: usize) -> usize {
        match self {
            Self::Plain(line) => at.min(line.len()),
            Self::Short(line) if visible::is_plain(line) => at.min(line.len()),
            Self::Short(line) => {
                places(line).take_while(|(place, _)| *place <= at).last().map_or(0, |(_, drawn)| drawn)
            }
            Self::Long(Expanded { places, .. }) => {
                let ix = places.partition_point(|(place, _)| *place as usize <= at);
                ix.checked_sub(1).map_or(0, |ix| places[ix].1 as usize)
            }
        }
    }

    /// The place in the line of the place `at` in it as it is drawn.
    pub fn to_source(&self, at: usize) -> usize {
        match self {
            Self::Plain(line) => at.min(line.len()),
            Self::Short(line) if visible::is_plain(line) => at.min(line.len()),
            Self::Short(line) => {
                places(line).take_while(|(_, drawn)| *drawn <= at).last().map_or(0, |(place, _)| place)
            }
            Self::Long(Expanded { places, .. }) => {
                let ix = places.partition_point(|(_, drawn)| *drawn as usize <= at);
                ix.checked_sub(1).map_or(0, |ix| places[ix].0 as usize)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The line read each time, and found once.
    fn both(line: &str, check: impl Fn(LineText)) {
        check(LineText::Short(line));
        check(LineText::Long(&Expanded::new(line)));
    }

    #[test]
    fn tabs_are_drawn_as_spaces_and_kept_in_the_text() {
        let line = "\ta\té\tb";
        assert_eq!(expand(line), "    a   é   b");
        both(line, |text| {
            assert_eq!(text.part(4..14), "a   é   b");
            // Both ways, for every character and the end.
            for (at, place) in [(0, 0), (1, 4), (2, 5), (3, 8), (5, 10), (6, 13), (7, 14)] {
                assert_eq!((text.to_drawn(at), text.to_source(place)), (place, at));
            }
            assert_eq!(text.to_source(6), 2, "within a tab");
        });
        both("ab", |text| assert_eq!((text.to_drawn(1), text.to_source(9)), (1, 2)));
        assert_eq!((LineText::Plain("ab").to_drawn(1), LineText::Plain("ab").to_source(9)), (1, 2));
    }

    #[test]
    fn what_doesnt_show_is_drawn_as_an_escape() {
        let line = "a\u{202e}b";
        assert_eq!(expand(line), "a\\u{202e}b");
        both(line, |text| {
            assert_eq!((text.to_drawn(4), text.to_source(9), text.to_source(5)), (9, 4, 1));
        });
    }
}
