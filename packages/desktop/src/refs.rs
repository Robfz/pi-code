//! References in text: to lines (`@src/app.ts:12`, `@3f2a9c1:./src/app.ts:40-45`) and to pull requests
//! (`#12`). A port of `packages/protocol`'s `code-refs.ts` and `pr-refs.ts`, and of the web's
//! `lib/refs.ts`. Ranges are in bytes.

use std::collections::HashSet;
use std::ops::Range;

/// GitHub numbers issues and pull requests with 32-bit integers.
const MAX_PR: u32 = i32::MAX as u32;

/// Lines of a file, from `start` to `end`, the first being 1.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CodeRef {
    /// From the conversation's folder, or absolute.
    pub path: String,
    pub start: u32,
    pub end: u32,
    /// The commit that has the lines, by its id or the start of it; None for the file on disk.
    pub rev: Option<String>,
}

/// What a text refers to.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Ref {
    Lines(CodeRef),
    /// The pull request with this number.
    Pr(u32),
}

/// The references in `text`, in order.
pub fn find_refs(text: &str) -> Vec<(Range<usize>, Ref)> {
    let lines = find_code_refs(text).into_iter();
    let mut refs: Vec<_> = lines.map(|(range, lines)| (range, Ref::Lines(lines))).collect();
    let lines = refs.len();
    for (at, _) in text.match_indices('#') {
        let digits = &text[at + 1..];
        let digits = &digits[..digits.bytes().take_while(u8::is_ascii_digit).count()];
        let end = at + 1 + digits.len();
        let goes_on = text[end..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
        let number = digits.parse().ok().filter(|number| (1..=MAX_PR).contains(number));
        let Some(number) = number.filter(|_| !digits.starts_with('0') && !goes_on) else { continue };
        // `@docs/#12-notes.md:3` names a file.
        let next = refs[..lines].partition_point(|(line, _)| line.end <= at);
        if refs[..lines].get(next).is_none_or(|(line, _)| line.start >= end) {
            refs.push((at..end, Ref::Pr(number)));
        }
    }
    refs.sort_by_key(|(range, _)| range.start);
    refs
}

/// The numbers of the pull requests that `text` names, each once, in order.
pub fn pr_ref_numbers(text: &str) -> Vec<u32> {
    let numbers = find_refs(text).into_iter().filter_map(|(_, reference)| match reference {
        Ref::Pr(number) => Some(number),
        Ref::Lines(_) => None,
    });
    let mut known = HashSet::new();
    numbers.filter(|number| known.insert(*number)).collect()
}

/// The text that refers to the lines, or None for a path that can't be written: an empty one, or with a
/// double quote or a line break.
pub fn format_code_ref(reference: &CodeRef) -> Option<String> {
    let CodeRef { path, start, end, rev } = reference;
    if path.is_empty() || path.contains(['"', '\r', '\n']) {
        return None;
    }
    let lines = if start == end { format!(":{start}") } else { format!(":{start}-{end}") };
    let (prefix, path) = match rev {
        None => ("@".to_owned(), path.clone()),
        // git finds `<rev>:<path>` from the top of the repository, and `<rev>:./<path>` from the folder.
        Some(rev) if path.starts_with("./") || path.starts_with("../") => (format!("@{rev}:"), path.clone()),
        Some(rev) => (format!("@{rev}:"), format!("./{path}")),
    };
    let bare = format!("{prefix}{path}{lines}");
    let expected = if rev.is_some() { path_after_rev(&path) } else { &path };
    let reads_back = find_code_refs(&bare)
        .first()
        .is_some_and(|(range, read)| *range == (0..bare.len()) && read.path == expected && read.rev == *rev);
    Some(if reads_back { bare } else { format!("{prefix}\"{path}\"{lines}") })
}

/// The number of the pull request `url` links to on GitHub, when it is one of `repo`'s (`owner/name`).
pub fn pr_of_url(url: &str, repo: &str) -> Option<u32> {
    const HOST: &str = "https://github.com/";
    let (host, path) = url.split_at_checked(HOST.len())?;
    let (owner, path) = path.split_at_checked(repo.len())?;
    if !host.eq_ignore_ascii_case(HOST) || !owner.eq_ignore_ascii_case(repo) {
        return None;
    }
    let number =
        path.split_at_checked("/pull/".len()).filter(|(pull, _)| pull.eq_ignore_ascii_case("/pull/"))?.1;
    let number = number.split(['/', '?', '#']).next()?;
    let is_number = number.bytes().all(|byte| byte.is_ascii_digit()) && !number.starts_with('0');
    number.parse().ok().filter(|number| is_number && *number <= MAX_PR)
}

/// Whether JavaScript takes the character for a space: the web client reads the same texts.
pub fn is_space(c: char) -> bool {
    c == '\u{feff}' || c.is_whitespace() && c != '\u{85}'
}

fn find_code_refs(text: &str) -> Vec<(Range<usize>, CodeRef)> {
    let mut refs = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find('@').map(|at| from + at) {
        let found = can_start(text, at).then(|| code_ref_at(text, at)).flatten();
        from = found.as_ref().map_or(at + 1, |(end, _)| *end);
        refs.extend(found.map(|(end, reference)| (at..end, reference)));
    }
    refs
}

/// Whether a line reference may start at `at`: at the text's start, after whitespace or a backtick.
pub fn can_start(text: &str, at: usize) -> bool {
    text[..at].chars().next_back().is_none_or(|before| before == '`' || is_space(before))
}

/// The end of the revision (`3f2a9c1:`) at `at`, if there is one.
pub fn rev_end(text: &str, at: usize) -> Option<usize> {
    let is_hex = |byte: &u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
    let length = text[at..].bytes().take_while(is_hex).count();
    let end = at + length;
    ((7..=40).contains(&length) && text[end..].starts_with(':')).then_some(end + 1)
}

/// The line reference whose `@` is at `at`, and its end.
fn code_ref_at(text: &str, at: usize) -> Option<(usize, CodeRef)> {
    let at = at + 1;
    let of_revision = rev_end(text, at).and_then(|start| {
        let (end, found) = path_and_lines(text, start)?;
        let rev = Some(text[at..start - 1].to_owned());
        Some((end, CodeRef { path: path_after_rev(&found.path).to_owned(), rev, ..found }))
    });
    of_revision.or_else(|| path_and_lines(text, at))
}

/// A path as it is read after a revision: git's `./`, for "from this folder", isn't part of it.
fn path_after_rev(path: &str) -> &str {
    path.strip_prefix("./").filter(|path| !path.is_empty()).unwrap_or(path)
}

/// The quoted or bare path at `at` with its lines, and their end.
fn path_and_lines(text: &str, at: usize) -> Option<(usize, CodeRef)> {
    let found = |path: &str, (to, start, end)| (to, CodeRef { path: path.to_owned(), start, end, rev: None });
    let rest = &text[at..];
    if let Some(quoted) = rest.strip_prefix('"') {
        let path = &quoted[..quoted.find('"')?];
        if path.is_empty() || path.contains(['\r', '\n']) {
            return None;
        }
        return Some(found(path, lines_at(text, at + path.len() + 2)?));
    }
    // A bare path can have colons: the first `:N` that ends a reference has the lines.
    for (ix, char) in rest.char_indices() {
        if matches!(char, '"' | '`') || is_space(char) {
            return None;
        }
        if char == ':'
            && ix > 0
            && let Some(lines) = lines_at(text, at + ix)
        {
            return Some(found(&rest[..ix], lines));
        }
    }
    None
}

/// The end of `:N` or `:N-M` at `at` and the two lines, when a reference may end there.
fn lines_at(text: &str, at: usize) -> Option<(usize, u32, u32)> {
    let number = |text: &str| {
        let length = text.bytes().take_while(u8::is_ascii_digit).count();
        (length > 0 && !text.starts_with('0')).then(|| (text[..length].parse().unwrap_or(f64::MAX), length))
    };
    let lines = text[at..].strip_prefix(':')?;
    let (start, length) = number(lines)?;
    let last = lines[length..].strip_prefix('-').and_then(number);
    let length = length + last.map_or(0, |(_, length)| length + 1);
    let end = last.map_or(start, |(end, _)| end);
    let after = lines[length..].chars().next();
    let ends = after.is_none_or(|after| "`.,;:!?)]}'\"".contains(after) || is_space(after));
    // As floats, so that numbers of any length compare as in JavaScript. No file has as many lines.
    (ends && (last.is_none() || end > start)).then_some((at + 1 + length, start as u32, end as u32))
}

#[cfg(test)]
mod tests {
    use super::{CodeRef, Ref, find_refs, format_code_ref, pr_of_url, pr_ref_numbers};

    fn lines(text: &str) -> Vec<&str> {
        let refs = find_refs(text).into_iter().filter(|(_, kind)| matches!(kind, Ref::Lines(_)));
        refs.map(|(range, _)| &text[range]).collect()
    }

    fn prs(text: &str) -> Vec<(&str, u32)> {
        let number = |(range, kind)| match kind {
            Ref::Pr(number) => Some((&text[range], number)),
            Ref::Lines(_) => None,
        };
        find_refs(text).into_iter().filter_map(number).collect()
    }

    #[test]
    fn finds_line_references() {
        let (sha, long) = (format!("@{}:a.ts:1", "a".repeat(40)), format!("@{}:a.ts:1", "a".repeat(41)));
        for text in [
            "@src/app.ts:42",
            "@src/app.ts:40-45",
            "@\"my dir/a.ts\":40-45",
            "@3f2a9c1:./src/app.ts:40-45",
            "@abc1234:src/a.ts:4",
            "@abc1234:../x.ts:4",
            &sha,
            "@abc1234:\"./my dir/a.ts\":2",
            "@abc1234:4",
            &long,
            "@ABC1234:a.ts:1",
            "@HEAD:a.ts:3",
            "@a:b.ts:4",
            "@/home/me/a.ts:7",
            "@scope/pkg/index.ts:1",
        ] {
            assert_eq!(lines(text), [text]);
        }
        assert_eq!(lines("@src/a.ts:12:5"), ["@src/a.ts:12"]);
        assert_eq!(
            lines("Look at `@a.ts:3`, then @b.ts:4-5. Also (see @c.ts:6)."),
            ["@a.ts:3", "@b.ts:4-5", "@c.ts:6"]
        );
        assert_eq!(lines("@a.ts:1 and @\"b c.ts\":2-3"), ["@a.ts:1", "@\"b c.ts\":2-3"]);
        assert_eq!(lines("@someone @a.ts:2"), ["@a.ts:2"]);
        assert_eq!(lines("x@a.ts:1 @b.ts:2"), ["@b.ts:2"]);
        assert_eq!(lines("año 🎉 @a.ts:3"), ["@a.ts:3"]);
    }

    #[test]
    fn ignores_what_is_no_line_reference() {
        for text in [
            "@scope/pkg",
            "@someone",
            "@a.ts",
            "a@b.c:25",
            "(@a.ts:3)",
            "src/a.ts:3",
            "@a.ts:12-",
            "@a.ts:5-3",
            "@a.ts:5-5",
            "@a.ts:0",
            "@a.ts:05",
            "@a.ts:1-05",
            "@a.ts:3x",
            "@a.ts:3-x",
            "@:3",
            "@\"\":3",
            "@\"a.ts:3",
            "@\"a\nb.ts\":3",
            "@\"a b.ts\" :3",
            "@a`b.ts:3",
            "@a\"b.ts:3",
            "@a.ts :3",
        ] {
            assert!(lines(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn a_line_reference_starts_and_ends_at_the_edge_of_a_word() {
        for text in ["@a.ts:3 x", "see @a.ts:3", "see\t@a.ts:3", "see\n@a.ts:3", "see `@a.ts:3`"] {
            assert_eq!(lines(text), ["@a.ts:3"], "{text}");
        }
        for after in "`.,;:!?)]}'\" \n".chars() {
            assert_eq!(lines(&format!("@a.ts:3{after}x")), ["@a.ts:3"]);
            assert_eq!(lines(&format!("@a.ts:3-4{after}")), ["@a.ts:3-4"]);
        }
    }

    fn code_ref(path: &str, start: u32, end: u32, rev: Option<&str>) -> CodeRef {
        CodeRef { path: path.into(), start, end, rev: rev.map(Into::into) }
    }

    #[test]
    fn reads_the_lines_a_reference_names() {
        for (text, expected) in [
            ("@src/app.ts:42", code_ref("src/app.ts", 42, 42, None)),
            ("@\"my dir/a.ts\":40-45", code_ref("my dir/a.ts", 40, 45, None)),
            ("@3f2a9c1:./src/app.ts:40-45", code_ref("src/app.ts", 40, 45, Some("3f2a9c1"))),
            ("@abc1234:../x.ts:4", code_ref("../x.ts", 4, 4, Some("abc1234"))),
            ("@abc1234:\"./my dir/a.ts\":2", code_ref("my dir/a.ts", 2, 2, Some("abc1234"))),
            ("@abc1234:4", code_ref("abc1234", 4, 4, None)),
            ("@a.ts:3-99999999999999999999", code_ref("a.ts", 3, u32::MAX, None)),
        ] {
            assert_eq!(find_refs(text), [(0..text.len(), Ref::Lines(expected))]);
        }
    }

    #[test]
    fn writes_references_that_read_back() {
        for (path, rev, expected) in [
            ("src/a.ts", None, "@src/a.ts:4-9"),
            ("my dir/a.ts", None, "@\"my dir/a.ts\":4-9"),
            ("abc1234:a.ts", None, "@\"abc1234:a.ts\":4-9"),
            ("a:3", None, "@\"a:3\":4-9"),
            ("ñandú/🎉.ts", None, "@ñandú/🎉.ts:4-9"),
            ("src/a.ts", Some("abc1234"), "@abc1234:./src/a.ts:4-9"),
            ("../x.ts", Some("abc1234"), "@abc1234:../x.ts:4-9"),
            ("a b.ts", Some("abc1234"), "@abc1234:\"./a b.ts\":4-9"),
        ] {
            let reference = code_ref(path, 4, 9, rev);
            assert_eq!(format_code_ref(&reference).as_deref(), Some(expected));
            assert_eq!(find_refs(expected), [(0..expected.len(), Ref::Lines(reference))]);
        }
        assert_eq!(format_code_ref(&code_ref("a.ts", 4, 4, None)).as_deref(), Some("@a.ts:4"));
        for path in ["", "a\"b.ts", "a\nb.ts", "a\rb.ts"] {
            assert_eq!(format_code_ref(&code_ref(path, 1, 1, None)), None);
        }
    }

    #[test]
    fn a_text_names_each_pull_request_once() {
        assert_eq!(pr_ref_numbers("Compare #8 with #7, @x/#2.ts:1, then #8"), [8, 7]);
        assert!(pr_ref_numbers("no refs here").is_empty());
        let many: String = (1..=200_000).chain(1..=200_000).map(|number| format!("#{number} ")).collect();
        assert!(pr_ref_numbers(&many).into_iter().eq(1..=200_000));
    }

    #[test]
    fn finds_pull_requests() {
        assert_eq!(prs("look at #7 and (#123), then a#9."), [("#7", 7), ("#123", 123), ("#9", 9)]);
        assert_eq!(prs("x##4 #5.\n#6-#7"), [("#4", 4), ("#5", 5), ("#6", 6), ("#7", 7)]);
        assert!(prs("#0 #012 #12a #3_ #x # 5").is_empty());
        assert_eq!(prs("#2147483647 #2147483648 #99999999999999999999"), [("#2147483647", 2147483647)]);
        assert_eq!(prs("@docs/#12-notes.md:3 and #5"), [("#5", 5)]);
        assert_eq!(prs("@a.ts:4#9"), [("#9", 9)]);
        let mixed = "#1 @x/#2.ts:1 #3 #4 @y/#5.ts:2 @z/#6.ts:3 #7";
        assert_eq!(prs(mixed), [("#1", 1), ("#3", 3), ("#4", 4), ("#7", 7)]);
    }

    #[test]
    fn reads_the_pull_request_a_url_links_to() {
        for path in ["pull/12", "pull/12/", "pull/12/files", "pull/12?diff=split", "pull/12#discussion_r1"] {
            assert_eq!(pr_of_url(&format!("https://github.com/octo/repo/{path}"), "octo/repo"), Some(12));
        }
        assert_eq!(pr_of_url("https://GitHub.com/Octo/Repo/pull/12", "octo/repo"), Some(12));
        for url in [
            "https://github.com/other/repo/pull/12",
            "https://github.com/octo/repo-two/pull/12",
            "https://github.com/octo/repo/issues/12",
            "https://github.com/octo/repo/pull/012",
            "https://github.com/octo/repo/pull/12x",
            "https://github.com/octo/repo/pull/",
            "https://github.com/octo/repo/pull/2147483648",
            "http://github.com/octo/repo/pull/12",
            "https://github.com.evil/octo/repo/pull/12",
        ] {
            assert_eq!(pr_of_url(url, "octo/repo"), None, "{url}");
        }
    }
}
