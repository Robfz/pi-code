use super::*;
use crate::views::lines::{Change, Mark};

/// The lines of a diff as a patch has them, with their numbers, and its strips.
fn drawn(expanded: &Expanded) -> Vec<String> {
    let DiffText { text, diff } = &expanded.diff;
    let strip = |line: usize| {
        diff.strips.iter().enumerate().filter(move |(_, strip)| strip.line == line).map(|(ix, strip)| {
            let gap = expanded.gaps.iter().find(|gap| gap.strip == ix);
            let directions = gap.map(|gap| format!(" {}{:?}", gap.ix, gap.directions)).unwrap_or_default();
            format!("[{}]{directions}", strip.label)
        })
    };
    let mut drawn = Vec::new();
    for (ix, (line, mark)) in text.split('\n').zip(&diff.marks).enumerate() {
        drawn.extend(strip(ix));
        let sign = match mark.change {
            None => ' ',
            Some(Change::Added) => '+',
            Some(Change::Removed) => '-',
        };
        let number = |side: usize| mark.numbers[side].map_or("·".into(), |number| number.to_string());
        drawn.push(format!("{} {} {sign}{line}", number(0), number(1)));
    }
    drawn.extend(strip(diff.marks.len()));
    drawn
}

fn shown(steps: &[(usize, Direction)]) -> Shown {
    let mut shown = Shown::default();
    steps.iter().for_each(|(gap, direction)| shown.add(*gap, *direction));
    shown
}

fn lines(range: std::ops::RangeInclusive<usize>) -> String {
    range.map(|line| format!("line {line}\n")).collect()
}

/// `count` lines, of which those in `changed` are new.
fn changed(count: usize, changed: &[usize]) -> String {
    let line =
        |line| if changed.contains(&line) { format!("new {line}\n") } else { format!("line {line}\n") };
    (1..=count).map(line).collect()
}

const PATCH: &str = "@@ -50,3 +50,4 @@ fn f()\n line 50\n-line 51\n+new 51\n+more\n line 52\n\
                     @@ -60,7 +61,7 @@ fn g()\n line 60\n line 61\n line 62\n-line 63\n+new 63\n line 64\n line 65\n line 66\n";

fn text() -> String {
    lines(1..=50) + "new 51\nmore\n" + &lines(52..=62) + "new 63\n" + &lines(64..=200)
}

#[test]
fn a_patch_offers_the_lines_around_its_hunks() {
    let alone = drawn(&read(PATCH));
    assert_eq!(alone[0], "[49 unchanged lines · fn f()] 0[Up]");
    assert_eq!(alone[6], "[7 unchanged lines · fn g()] 1[All]");
    assert_eq!(alone.last().unwrap(), "[The rest of the file] 2[Down]");
    // Once the file is read, how much is left of it is known.
    let read = drawn(&expand(PATCH, &text(), &Shown::default()).unwrap());
    assert_eq!(read.last().unwrap(), "[134 unchanged lines] 2[Down]");
    assert_eq!(read[..read.len() - 1], alone[..alone.len() - 1]);
}

#[test]
fn lines_are_shown_forty_at_a_time_from_the_side_that_was_asked_for() {
    let up = drawn(&expand(PATCH, &text(), &shown(&[(0, Direction::Up)])).unwrap());
    // What the hunk is in may be among the lines shown.
    assert_eq!(up[..2], ["[9 unchanged lines] 0[All]", "10 10  line 10"]);
    assert_eq!(up[40..42], ["49 49  line 49", "50 50  line 50"]);
    let down = drawn(&expand(PATCH, &text(), &shown(&[(2, Direction::Down)])).unwrap());
    assert_eq!(down[down.len() - 42..][..2], ["66 67  line 66", "67 68  line 67"]);
    assert_eq!(down[down.len() - 2..], ["106 107  line 106", "[94 unchanged lines] 2[Down]"]);

    let text = changed(300, &[100, 200]);
    let patch = "@@ -100 +100 @@\n-line 100\n+new 100\n@@ -200 +200 @@ h\n-line 200\n+new 200\n";
    let both = drawn(&expand(patch, &text, &shown(&[(1, Direction::Down), (1, Direction::Up)])).unwrap());
    let strip = both.iter().position(|line| line.contains(" 1[")).unwrap();
    let around = ["140 140  line 140", "[19 unchanged lines] 1[All]", "160 160  line 160"];
    assert_eq!(both[strip - 1..=strip + 1], around);
    let (alone, one) = (read(patch), expand(patch, &text, &shown(&[(1, Direction::Down)])).unwrap());
    assert_eq!(alone.gaps[1].directions, [Direction::Down, Direction::Up]);
    assert_eq!(one.gaps[1].directions, [Direction::Down, Direction::Up], "59 are left");
}

#[test]
fn hunks_that_meet_become_one() {
    let expanded = expand(PATCH, &text(), &shown(&[(1, Direction::All)])).unwrap();
    assert_eq!(expanded.diff.diff.hunks, [0], "coloured together");
    let drawn = drawn(&expanded);
    assert_eq!(drawn[5..8], ["52 53  line 52", "53 54  line 53", "54 55  line 54"]);
    assert!(drawn[6..drawn.len() - 1].iter().all(|line| !line.starts_with('[')));

    let all = [0, 1, 2].map(|gap| (gap, Direction::All));
    let whole = expand(PATCH, &text(), &shown(&all)).unwrap();
    assert!(whole.gaps.is_empty() && whole.diff.diff.strips.is_empty());
    assert_eq!(whole.diff.diff.marks.len(), 203);
    assert_eq!(whole.diff.diff.marks[0], Mark { numbers: [Some(1), Some(1)], change: None, emphasis: None });
}

#[test]
fn a_text_that_isnt_of_the_patch_is_refused() {
    let shown = Shown::default();
    let fits = |text: &str| expand(PATCH, text, &shown).is_some();
    assert!(fits(&text()));
    // A line of a hunk changed, one was added before it, and the end is gone.
    assert!(!fits(&text().replace("new 63", "newer 63")));
    assert!(!fits(&text().replace("line 64\n", "line sixty-four\n")));
    assert!(!fits(&format!("a line\n{}", text())));
    assert!(!fits(&lines(1..=50)));
    assert!(!fits(""));
    // Of what is between the hunks nothing is known.
    assert!(fits(&text().replace("line 55\n", "other\n")));
}

#[test]
fn the_ends_of_a_file_are_as_they_are() {
    let whole = |patch: &str, text: &str| {
        let gaps = [0, 1].map(|gap| (gap, Direction::All));
        drawn(&expand(patch, text, &shown(&gaps)).unwrap())
    };
    // The last line has no line break: the patch says so only where it has the line.
    let patch = "@@ -1,4 +1,4 @@\n-a\n+A\n b\n c\n d\n";
    assert_eq!(drawn(&read(patch)).last().unwrap(), "[The rest of the file] 1[Down]");
    let end = whole(patch, "A\nb\nc\nd\ne");
    assert_eq!(end[5..], ["5 5  e", "[No newline at end of file]"]);
    // The file ends where the hunk does.
    assert_eq!(whole(patch, "A\nb\nc\nd\n").last().unwrap(), "4 4  d");
    assert_eq!(whole(patch, "A\nb\nc\nd").last().unwrap(), "4 4  d");
    // The empty line at the end is one.
    assert_eq!(whole(patch, "A\nb\nc\nd\n\n").last().unwrap(), "5 5  ");

    // Fewer unchanged lines than git puts there, or none after the change, are the last.
    for patch in [
        "@@ -1,3 +1,3 @@\n-a\n+A\n b\n c\n",
        "@@ -2,4 +2,3 @@\n b\n c\n d\n-e\n",
        "@@ -1,4 +1,4 @@\n-a\n+A\n b\n c\n d\n\\ No newline at end of file\n",
        // Added and deleted: a side is empty.
        "@@ -0,0 +1,4 @@\n+a\n+b\n+c\n+d\n",
        "@@ -1,4 +0,0 @@\n-a\n-b\n-c\n-d\n",
    ] {
        assert!(read(patch).gaps.iter().all(|gap| gap.ix == 0), "{patch}");
    }
    assert!(expand("@@ -1,2 +0,0 @@\n-a\n-b\n", "", &Shown::default()).is_some());
    assert!(expand("@@ -0,0 +1 @@\n+a\n", "a\n", &Shown::default()).is_some());
}

#[test]
fn line_breaks_of_windows_are_left_out() {
    let patch = "@@ -5,3 +5,3 @@\n 5\r\n-6\r\n+six\r\n 7\r\n";
    let text = "1\r\n2\r\n3\r\n4\r\n5\r\nsix\r\n7\r\n";
    let expected = ["1 1  1", "2 2  2", "3 3  3", "4 4  4", "5 5  5", "6 ·  -6", "· 6  +six", "7 7  7"];
    let expected = expected.map(|line| line.replace("  -", " -").replace("  +", " +"));
    let all = shown(&[(0, Direction::All)]);
    assert_eq!(drawn(&expand(patch, text, &all).unwrap()), expected);
    // Git compares the file on disk without them where `core.autocrlf` says so.
    assert_eq!(drawn(&expand(&patch.replace('\r', ""), text, &all).unwrap()), expected);
}

#[test]
fn a_patch_whose_places_make_no_sense_offers_nothing() {
    for patch in [
        "",
        "Binary files differ\n",
        "old mode 100644\nnew mode 100755\n",
        "@@ nonsense\n+a\n b\n c\n d\n",
        // One line more is left out before the change than after it.
        "@@ -9,4 +8,3 @@\n-a\n b\n c\n d\n",
        // The second starts within the first.
        "@@ -9,4 +9,3 @@\n-a\n b\n c\n d\n@@ -10,4 +9,3 @@\n-a\n b\n c\n d\n",
        "@@ -0 +0 @@\n-a\n+b\n",
    ] {
        assert!(read(patch).gaps.is_empty(), "{patch}");
        let lines = from_patch(patch).diff.marks.len();
        assert_eq!(read(patch).diff.diff.marks.len(), lines);
    }
}

/// Numbers that are the same every time.
struct Random(u64);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % end
    }
}

type Edit = Vec<(char, String)>;

/// A file of up to some hundred lines that a few places are changed in.
fn edit(random: &mut Random) -> Edit {
    let mut edit = Edit::new();
    for _ in 0..random.below(5) {
        // Often too few to part two hunks, and now and then more than two steps.
        let same = [random.below(9), random.below(50), random.below(130)][random.below(3)];
        edit.extend((0..same).map(|_| (' ', format!("same {}", random.below(4)))));
        edit.extend((0..random.below(4)).map(|_| ('-', format!("old {}", random.below(4)))));
        edit.extend((0..random.below(4)).map(|_| ('+', format!("new {}", random.below(4)))));
    }
    edit.extend((0..random.below(60)).map(|_| (' ', "same".into())));
    edit
}

fn side(edit: &Edit, sign: char) -> Vec<&str> {
    edit.iter().filter(|(other, _)| [' ', sign].contains(other)).map(|(_, line)| &**line).collect()
}

/// As git writes it: three lines around each change, and one hunk where those of two meet.
fn patch(edit: &Edit) -> String {
    let near = |ix: usize| {
        let around = ix.saturating_sub(AROUND)..(ix + AROUND + 1).min(edit.len());
        edit[around].iter().any(|(sign, _)| *sign != ' ')
    };
    let mut patch = String::from("--- a\n+++ b\n");
    let (mut old, mut new, mut ix) = (0, 0, 0);
    while ix < edit.len() {
        if !near(ix) {
            (old, new, ix) = (old + 1, new + 1, ix + 1);
            continue;
        }
        let count = (ix..edit.len()).take_while(|ix| near(*ix)).count();
        let hunk = edit[ix..ix + count].to_vec();
        let (removed, added) = (side(&hunk, '-').len(), side(&hunk, '+').len());
        // A side without lines is numbered by the line before it.
        let start = |before: usize, count: usize| if count == 0 { before } else { before + 1 };
        patch += &format!("@@ -{},{removed} +{},{added} @@ scope\n", start(old, removed), start(new, added));
        hunk.iter().for_each(|(sign, line)| patch += &format!("{sign}{line}\n"));
        (old, new, ix) = (old + removed, new + added, ix + count);
    }
    patch
}

/// Applies the diff to the old file, which gives the new one. All that it says of that has to be so.
fn applied(expanded: &Expanded, old: &[&str]) -> Vec<String> {
    let DiffText { text, diff } = &expanded.diff;
    let mut old = old.iter().map(|line| line.to_string());
    let (mut before, mut after) = (0, Vec::new());
    let mut strips = diff.strips.iter().peekable();
    let lines = text.split('\n').zip(&diff.marks).map(Some).chain([None]);
    for (ix, line) in lines.enumerate() {
        while let Some(strip) = strips.next_if(|strip| strip.line == ix) {
            before += strip.hidden;
            after.extend(old.by_ref().take(strip.hidden));
        }
        let Some((line, mark)) = line else { break };
        if mark.change != Some(Change::Added) {
            before += 1;
            assert_eq!(old.next().as_deref(), Some(line));
            assert_eq!(mark.numbers[0], Some(before));
        }
        if mark.change != Some(Change::Removed) {
            after.push(line.to_owned());
            assert_eq!(mark.numbers[1], Some(after.len()));
        }
    }
    assert_eq!(old.next(), None, "the last strip stands for all that is left");
    after
}

#[test]
fn whatever_is_shown_the_diff_leads_from_one_file_to_the_other() {
    let mut random = Random(7);
    for _ in 0..2_000 {
        let edit = edit(&mut random);
        let (old, new, patch) = (side(&edit, '-'), side(&edit, '+'), patch(&edit));
        let text: String = new.iter().map(|line| format!("{line}\n")).collect();
        let mut shown = Shown::default();
        loop {
            let expanded = expand(&patch, &text, &shown).expect("the text is the patch's");
            if !patch.contains("@@") {
                assert!(expanded.gaps.is_empty());
                break;
            }
            assert_eq!(applied(&expanded, &old), new, "{patch}\n{shown:?}");
            let hidden = expanded.diff.diff.strips.iter().filter(|strip| strip.hidden > 0);
            assert_eq!(hidden.count(), expanded.gaps.len());
            if expanded.gaps.is_empty() {
                assert_eq!(expanded.diff.diff.marks.len(), edit.len());
                break;
            }
            let gap = &expanded.gaps[random.below(expanded.gaps.len())];
            shown.add(gap.ix, gap.directions[random.below(gap.directions.len())]);
        }
        // Without the text, all but the end is the same.
        let (alone, known) = (read(&patch), expand(&patch, &text, &Shown::default()).unwrap());
        assert_eq!(alone.diff.text, known.diff.text);
        let inner = |expanded: &Expanded| {
            let last = patch.matches("@@ scope").count();
            expanded.gaps.iter().filter(|gap| gap.ix < last).cloned().collect::<Vec<_>>()
        };
        assert_eq!(inner(&alone), inner(&known));
    }
}

/// More of them with `ROUNDS=1000000`.
#[test]
fn no_patch_or_file_breaks_what_is_made_of_it() {
    const PIECES: [&str; 34] = [
        "@@ -1,3 +1,3 @@",
        "@@ -1 +1 @@ f",
        "@@ -0,0 +1,2 @@",
        "@@ -5,2 +5,2 @@",
        "@@ -9,99 +9,99 @@",
        "@@ -4294967290,5 +4294967290,5 @@",
        "@@ -18446744073709551615 +1 @@",
        "@@ -4294967295 +1 @@",
        "@@ nonsense",
        "@@",
        "@@ -",
        "--- a",
        "+++ b",
        "diff --git a/x b/x",
        "\\ No newline at end of file",
        "+",
        "-",
        " ",
        "a",
        "+a",
        "-a",
        " a",
        "é",
        "a\u{301}",
        "👩\u{200d}💻",
        "\u{202e}",
        "\u{85}",
        "\0",
        "\t",
        "\r",
        "\r\n",
        "\n",
        "\n",
        "\n",
    ];
    let rounds = std::env::var("ROUNDS").ok().and_then(|rounds| rounds.parse().ok()).unwrap_or(20_000);
    let mut random = Random(11);
    let mut text = |length: usize| -> String {
        (0..random.below(length)).map(|_| PIECES[random.below(PIECES.len())]).collect()
    };
    let check = |expanded: &Expanded| {
        let DiffText { text, diff } = &expanded.diff;
        let lines: Vec<_> = text.split('\n').collect();
        assert!(lines.len() == diff.marks.len() || text.is_empty() && diff.marks.is_empty());
        for (line, mark) in lines.iter().zip(&diff.marks) {
            // It is on characters, or this panics.
            mark.emphasis.clone().map(|part| &line[part]);
            assert!(mark.numbers.iter().flatten().all(|number| u32::try_from(*number).is_ok()));
        }
        let places = diff.strips.iter().map(|strip| strip.line);
        assert!(places.clone().is_sorted() && places.max().is_none_or(|last| last <= diff.marks.len()));
        assert!(expanded.gaps.iter().all(|gap| gap.strip < diff.strips.len()));
    };
    for round in 0..rounds {
        let (patch, file) = (text(30), text(12));
        let alone = read(&patch);
        check(&alone);
        let mut shown = Shown::default();
        for gap in 0..round % 4 {
            shown.add(gap, [Direction::Down, Direction::Up, Direction::All][(round / 4 + gap) % 3]);
        }
        // A file that it does fit, from its own lines, when it starts at the first.
        let own = alone.diff.text.split('\n').zip(&alone.diff.diff.marks);
        let own = own.filter(|(_, mark)| mark.change != Some(Change::Removed));
        let own: String = own.map(|(line, _)| format!("{line}\n")).collect();
        for file in [file, own] {
            expand(&patch, &file, &shown).iter().for_each(&check);
        }
    }
}
