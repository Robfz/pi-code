//! The unchanged lines that a patch leaves out, shown from the text of the file. Without UI: which of them
//! are shown is in `Shown`, and `expand` makes the lines of the diff with them.
//!
//! A patch leaves out a gap before each hunk and one after the last. How long that one is, only the text
//! tells.

use pi_code_client::patch::{PatchLine, patch_lines};

use crate::tools::plural;
use crate::views::diff::{DiffText, from_lines, from_patch};
use crate::views::lines::Strip;

/// How many lines are shown at a time.
pub const STEP: usize = 40;
/// How many unchanged lines git puts around a change, unless the user's configuration has another number.
const AROUND: usize = 3;

/// Which lines of a gap to show next.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Direction {
    /// Those under the hunk before it.
    Down,
    /// Those over the hunk after it.
    Up,
    All,
}

/// How many lines are shown of each gap, at its start and at its end. It can say more than there are.
#[derive(Clone, Debug, Default)]
pub struct Shown(Vec<[usize; 2]>);

impl Shown {
    pub fn add(&mut self, gap: usize, direction: Direction) {
        if self.0.len() <= gap {
            self.0.resize(gap + 1, [0, 0]);
        }
        let [start, end] = &mut self.0[gap];
        match direction {
            Direction::Down => *start = start.saturating_add(STEP),
            Direction::Up => *end = end.saturating_add(STEP),
            Direction::All => (*start, *end) = (usize::MAX, usize::MAX),
        }
    }

    /// How many are shown at both ends of a gap of `size` lines.
    fn within(&self, gap: usize, size: usize) -> [usize; 2] {
        let [start, end] = self.0.get(gap).copied().unwrap_or_default();
        let end = end.min(size);
        [start.min(size - end), end]
    }
}

/// A strip that stands for lines which can be shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Gap {
    /// Its place in `Diff::strips`.
    pub strip: usize,
    /// Which gap of the patch it is.
    pub ix: usize,
    pub directions: &'static [Direction],
}

/// The lines of a diff, and which of its strips can be opened.
pub struct Expanded {
    pub diff: DiffText,
    pub gaps: Vec<Gap>,
}

/// The lines of `patch` alone.
pub fn read(patch: &str) -> Expanded {
    match hunks(patch) {
        Some(hunks) => arrange(&hunks, None, &Shown::default()),
        // Where its lines are isn't known.
        None => Expanded { diff: from_patch(patch), gaps: Vec::new() },
    }
}

/// The lines of `patch` with those around them that are `shown`, from `text`: the whole file after the
/// change. None when that isn't the file that the patch is of.
pub fn expand(patch: &str, text: &str, shown: &Shown) -> Option<Expanded> {
    let (hunks, text) = (hunks(patch)?, Text::new(text));
    hunks.iter().all(|hunk| hunk.fits(&text)).then(|| arrange(&hunks, Some(&text), shown))
}

/// The lines of a file.
struct Text<'a> {
    lines: Vec<&'a str>,
    /// Whether the last one has a line break.
    is_ended: bool,
}

impl<'a> Text<'a> {
    fn new(text: &'a str) -> Self {
        let (whole, is_ended) = text.strip_suffix('\n').map_or((text, false), |text| (text, true));
        let lines = if text.is_empty() { Vec::new() } else { whole.split('\n').collect() };
        Self { lines, is_ended }
    }
}

struct Hunk<'a> {
    /// The numbers of its first line, before and after the change.
    start: (usize, usize),
    /// Those of the line that comes after it.
    end: (usize, usize),
    scope: &'a str,
    lines: Vec<PatchLine<'a>>,
}

impl Hunk<'_> {
    /// Whether the lines it has after the change are where it says. With `core.autocrlf` git compares a file
    /// without its carriage returns, so they don't count.
    fn fits(&self, text: &Text) -> bool {
        let bare = |line: &str| line.trim_end_matches('\r').to_owned();
        let own = self.lines.iter().filter_map(|line| match line {
            PatchLine::Context(line) | PatchLine::Added(line) => Some(bare(line)),
            PatchLine::Removed(_) | PatchLine::NoNewline | PatchLine::Hunk { .. } => None,
        });
        let there = text.lines.get(self.start.1 - 1..self.end.1 - 1);
        there.is_some_and(|there| there.iter().map(|line| bare(line)).eq(own))
    }

    /// Whether the file may go on after it: else git would have put fewer lines after the change.
    fn may_go_on(&self) -> bool {
        let last = self.lines.iter().rev().take(AROUND);
        last.filter(|line| matches!(line, PatchLine::Context(_))).count() == AROUND
    }
}

/// None when a header can't be read, or doesn't go with the one before.
fn hunks(patch: &str) -> Option<Vec<Hunk<'_>>> {
    let mut hunks: Vec<Hunk> = Vec::new();
    for line in patch_lines(patch) {
        let (old, new) = match line {
            PatchLine::Hunk { starts, scope } => {
                let (start, before) = (starts?, hunks.last().map_or((1, 1), |hunk| hunk.end));
                let gap = [start.0.checked_sub(before.0)?, start.1.checked_sub(before.1)?];
                if gap[0] != gap[1] {
                    return None;
                }
                hunks.push(Hunk { start, end: start, scope, lines: Vec::new() });
                continue;
            }
            PatchLine::Context(_) => (1, 1),
            PatchLine::Added(_) => (0, 1),
            PatchLine::Removed(_) => (1, 0),
            PatchLine::NoNewline => (0, 0),
        };
        let hunk = hunks.last_mut()?;
        hunk.end = (hunk.end.0 + old, hunk.end.1 + new);
        hunk.lines.push(line);
    }
    Some(hunks)
}

/// The hunks with what is shown between them. Those with nothing hidden between them become one.
fn arrange(hunks: &[Hunk], text: Option<&Text>, shown: &Shown) -> Expanded {
    // The lines from the one numbered `first`.
    let context = |first: usize, count: usize| {
        let lines = text.and_then(|text| text.lines.get(first - 1..first - 1 + count)).unwrap_or_default();
        lines.iter().map(|line| PatchLine::Context(line))
    };
    let mut lines = Vec::new();
    // The gaps with something hidden.
    let mut left = Vec::new();
    let mut next = 1;
    for (ix, Hunk { start, end, scope, lines: own }) in hunks.iter().enumerate() {
        let size = start.1 - next;
        let [above, below] = shown.within(ix, size);
        let hidden = size - above - below;
        lines.extend(context(next, above));
        if hidden > 0 || ix == 0 {
            // What git says a hunk is in is over its first line, which can be in sight then.
            let scope = if below == 0 { scope } else { "" };
            lines.push(PatchLine::Hunk { starts: Some((start.0 - below, start.1 - below)), scope });
        }
        if hidden > 0 {
            left.push((ix, directions(ix, hunks.len(), Some(hidden))));
        }
        lines.extend(context(start.1 - below, below));
        lines.extend(own);
        next = end.1;
    }

    // None while the text isn't there to tell.
    let size = match hunks.last().filter(|hunk| hunk.may_go_on()) {
        Some(_) => text.map(|text| text.lines.len().saturating_sub(next - 1)),
        None => Some(0),
    };
    let above = shown.within(hunks.len(), size.unwrap_or(0)).iter().sum();
    let hidden = size.map(|size| size - above);
    lines.extend(context(next, above));
    if above > 0 && hidden == Some(0) && text.is_some_and(|text| !text.is_ended) {
        lines.push(PatchLine::NoNewline);
    }

    let mut diff = from_lines(lines.into_iter());
    let strips = diff.diff.strips.iter().enumerate().filter(|(_, strip)| strip.hidden > 0);
    let gap = |((strip, _), (ix, directions))| Gap { strip, ix, directions };
    let mut gaps: Vec<_> = strips.zip(left).map(gap).collect();
    if hidden != Some(0) {
        let label = hidden.map_or("The rest of the file".into(), |hidden| {
            plural(hidden, "unchanged line", "unchanged lines").into()
        });
        let ix = hunks.len();
        gaps.push(Gap { strip: diff.diff.strips.len(), ix, directions: directions(ix, ix, hidden) });
        let strip = Strip { line: diff.diff.marks.len(), label, hidden: hidden.unwrap_or(0) };
        diff.diff.strips.push(strip);
    }
    Expanded { diff, gaps }
}

/// What can be shown next of a gap with `hidden` lines, None when that isn't known.
fn directions(ix: usize, hunks: usize, hidden: Option<usize>) -> &'static [Direction] {
    match hidden {
        Some(hidden) if hidden <= STEP => &[Direction::All],
        _ if ix == 0 => &[Direction::Up],
        _ if ix == hunks => &[Direction::Down],
        _ => &[Direction::Down, Direction::Up],
    }
}

#[cfg(test)]
mod tests;
