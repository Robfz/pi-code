//! References in text: to lines (`@src/app.ts:12`, `@3f2a9c1:./src/app.ts:40-45`) and to pull requests
//! (`#12`). A port of `packages/protocol`'s `code-refs.ts` and `pr-refs.ts`, and of the web's
//! `lib/refs.ts`. Ranges are in bytes.

use std::ops::Range;

/// GitHub numbers issues and pull requests with 32-bit integers.
const MAX_PR: u32 = i32::MAX as u32;

/// What a text refers to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Ref {
    /// Lines of a file.
    Lines,
    /// The pull request with this number.
    Pr(u32),
}

/// The references in `text`, in order.
pub fn find_refs(text: &str) -> Vec<(Range<usize>, Ref)> {
    let mut refs: Vec<_> = find_line_refs(text).into_iter().map(|range| (range, Ref::Lines)).collect();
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

fn find_line_refs(text: &str) -> Vec<Range<usize>> {
    let mut refs = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find('@').map(|at| from + at) {
        let end = can_start(text, at).then(|| line_ref_end(text, at)).flatten();
        from = end.unwrap_or(at + 1);
        refs.extend(end.map(|end| at..end));
    }
    refs
}

/// Whether a line reference may start at `at`: at the text's start, after whitespace or a backtick.
pub fn can_start(text: &str, at: usize) -> bool {
    text[..at].chars().next_back().is_none_or(|before| before == '`' || before.is_whitespace())
}

/// The end of the revision (`3f2a9c1:`) at `at`, if there is one.
pub fn rev_end(text: &str, at: usize) -> Option<usize> {
    let is_hex = |byte: &u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
    let length = text[at..].bytes().take_while(is_hex).count();
    let end = at + length;
    ((7..=40).contains(&length) && text[end..].starts_with(':')).then_some(end + 1)
}

/// The end of the line reference whose `@` is at `at`.
fn line_ref_end(text: &str, at: usize) -> Option<usize> {
    let of_revision = rev_end(text, at + 1).and_then(|path| path_and_lines_end(text, path));
    of_revision.or_else(|| path_and_lines_end(text, at + 1))
}

/// The end of a quoted or bare path at `at` and of its lines.
fn path_and_lines_end(text: &str, at: usize) -> Option<usize> {
    let rest = &text[at..];
    if let Some(quoted) = rest.strip_prefix('"') {
        let length = quoted.find('"').filter(|length| *length > 0)?;
        let is_one_line = !quoted[..length].contains(['\r', '\n']);
        return is_one_line.then(|| lines_end(text, at + length + 2)).flatten();
    }
    // A bare path can have colons: the first `:N` that ends a reference has the lines.
    for (ix, char) in rest.char_indices() {
        if matches!(char, '"' | '`') || char.is_whitespace() {
            return None;
        }
        if char == ':'
            && ix > 0
            && let Some(end) = lines_end(text, at + ix)
        {
            return Some(end);
        }
    }
    None
}

/// The end of `:N` or `:N-M` at `at`, when a reference may end there.
fn lines_end(text: &str, at: usize) -> Option<usize> {
    let number = |text: &str| {
        let length = text.bytes().take_while(u8::is_ascii_digit).count();
        (length > 0 && !text.starts_with('0')).then(|| (text[..length].parse().unwrap_or(f64::MAX), length))
    };
    let lines = text[at..].strip_prefix(':')?;
    let (start, length) = number(lines)?;
    let last = lines[length..].strip_prefix('-').and_then(number);
    let length = length + last.map_or(0, |(_, length)| length + 1);
    let is_range = last.is_none_or(|(end, _)| end > start);
    let after = lines[length..].chars().next();
    let ends = after.is_none_or(|after| "`.,;:!?)]}'\"".contains(after) || after.is_whitespace());
    (is_range && ends).then_some(at + 1 + length)
}

#[cfg(test)]
mod tests {
    use super::{Ref, find_refs, pr_of_url};

    fn lines(text: &str) -> Vec<&str> {
        let refs = find_refs(text).into_iter().filter(|(_, kind)| *kind == Ref::Lines);
        refs.map(|(range, _)| &text[range]).collect()
    }

    fn prs(text: &str) -> Vec<(&str, u32)> {
        let number = |(range, kind)| match kind {
            Ref::Pr(number) => Some((&text[range], number)),
            Ref::Lines => None,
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
