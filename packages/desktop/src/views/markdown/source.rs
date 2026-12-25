//! The Markdown that `TextView` is given for a text: the same, but for two things that its extensions
//! can't do, as they only see the nodes that the parser makes.
//!
//! - A line break in a paragraph is kept, as pi's TUI and the web client do: two spaces before it make it
//!   a hard one.
//! - A reference (`refs`) becomes a code span, which `inline.rs` draws as a chip.
//!
//! Neither happens in code or HTML, which `blocks.rs` tells from text. And two things are bounded, as the
//! text can be anyone's and parsing it takes stack and time for what is in each other: how many quotes and
//! items are (`MAX_CONTAINERS`), and how much emphasis in a paragraph can be (`MAX_MARKS`). What is over
//! that shows as it is written. `nesting.rs` has the rest.
//!
//! A text that grows gives Markdown that grows: only its last line is read again, and what was given for
//! it stands. For that, a word that may become a reference is held back until it is complete.

use std::borrow::Cow;
use std::ops::Range;

use gpui_kit::SharedString;
use pi_code_client::refs::{can_start, find_refs, rev_end};

use super::blocks::{Blocks, Kind};

/// The code span of a reference: the quotes tell it from one that the text has.
pub const REF_QUOTE: &str = "``";
/// The most characters in a paragraph that may start emphasis, without those that end in the next few words.
/// Parsing them takes time by their square, and stack.
const MAX_MARKS: usize = 400;

/// A text as it is turned into Markdown.
pub struct Source {
    /// Whether its references are marked.
    refs: bool,
    text: SharedString,
    /// Where its last line starts.
    line: usize,
    /// How much was given of the Markdown of that line, and before it.
    given: usize,
    given_before: usize,
    blocks: Blocks,
    /// The marks of emphasis in the paragraph that the last line is in, before that line.
    marks: usize,
    /// Whether that line defines something.
    defines: bool,
    /// Whether the last text was complete, and whether that gave a word that was held back until then: more
    /// text may make another one of it.
    is_done: bool,
    is_final: bool,
}

/// What to do to the Markdown that was given.
#[derive(Debug, PartialEq)]
pub enum Change {
    None,
    Append(String),
    Replace(String),
}

impl Source {
    pub fn new(refs: bool) -> Self {
        Self {
            refs,
            text: SharedString::default(),
            line: 0,
            given: 0,
            given_before: 0,
            blocks: Blocks::default(),
            marks: 0,
            defines: false,
            is_done: false,
            is_final: false,
        }
    }

    /// Brings the Markdown up to `text`, which more follows if it `streams`.
    pub fn update(&mut self, text: &SharedString, streams: bool) -> Change {
        let is_same = self.text.as_ptr() == text.as_ptr() && self.text.len() == text.len();
        if (is_same || self.text == *text) && (streams || self.is_done) {
            return Change::None;
        }
        let extends = !self.text.is_empty() && !self.is_final && text.starts_with(&*self.text);
        if !extends {
            *self = Self::new(self.refs);
        }
        self.text = text.clone();
        self.is_done = !streams;
        let mut more = String::new();
        loop {
            let rest = &text[self.line..];
            let length = rest.find(['\n', '\r']).unwrap_or(rest.len());
            let (line, after) = rest.split_at(length);
            // The other half of the line break may be still to come.
            let ended = !after.is_empty() && !(after == "\r" && streams);
            let mut blocks = self.blocks.clone();
            let (markdown, marks) = self.convert(line, &mut blocks, ended, streams);
            let Some(new) = markdown.get(self.given..) else {
                // Emphasis over the limit, in a line that turned out to be something else.
                *self = Self::new(self.refs);
                return self.update(text, streams);
            };
            more.push_str(new);
            if !ended {
                self.given = markdown.len();
                self.defines = blocks.has_definitions();
                self.is_final =
                    !streams && self.convert(line, &mut self.blocks.clone(), false, true).0 != markdown;
                break;
            }
            (self.blocks, self.marks) = (blocks, marks);
            self.given_before += markdown.len();
            self.given = 0;
            self.line += length + if after.starts_with("\r\n") { 2 } else { 1 };
        }
        match (extends, more.is_empty()) {
            (false, _) => Change::Replace(more),
            (true, false) => Change::Append(more),
            (true, true) => Change::None,
        }
    }

    /// Where the code block starts, in the Markdown, that no fence has closed yet.
    pub fn open_code(&self) -> Option<usize> {
        self.blocks.open_code()
    }

    /// Whether the text defines links or footnotes: only parsed whole does the Markdown before them know.
    pub fn has_definitions(&self) -> bool {
        self.defines
    }

    /// The Markdown of a line, which more follows if it hasn't `ended` and the text `streams`, and the marks
    /// of emphasis in its paragraph so far.
    fn convert<'a>(
        &self,
        line: &'a str,
        blocks: &mut Blocks,
        ended: bool,
        streams: bool,
    ) -> (Cow<'a, str>, usize) {
        let before_line = blocks.clone();
        let read = blocks.read(line, self.given_before);
        let goes_on = !ended && streams;
        if read.kind != Kind::Text {
            return (if ended { format!("{line}\n").into() } else { line.into() }, 0);
        }
        if let Some(undecided) = read.undecided.filter(|_| goes_on) {
            return (line[..undecided].into(), 0);
        }
        let (before, text) = line.split_at(read.escape.unwrap_or(read.content));
        let marked = if self.refs { mark_refs(text, goes_on) } else { text.into() };
        let mut marks = if read.goes_on { self.marks } else { 0 };
        let marked = limit_marks(marked, &mut marks, goes_on);
        let escape = if read.escape.is_some() { "\\" } else { "" };
        let written = text.trim_end();
        let end = match ended {
            true if written.is_empty() || written.ends_with('\\') => "\n",
            true => "  \n",
            false => "",
        };
        let markdown = match marked {
            // As it is written, but maybe without its end.
            Cow::Borrowed(marked) if escape.is_empty() && end.is_empty() => {
                line[..before.len() + marked.len()].into()
            }
            marked => {
                let starts_as_written = marked.as_bytes().first() == text.as_bytes().first();
                // The parser takes no line for a row of a table that starts with code, or with `#`.
                let is_ref = marked.starts_with(REF_QUOTE) && text.starts_with('@');
                let space = if is_ref && before.is_empty() { " " } else { "" };
                let markdown = format!("{before}{escape}{space}{marked}{end}");
                // What a line starts with can make another block of it.
                if !escape.is_empty() || !starts_as_written {
                    *blocks = before_line;
                    blocks.read(markdown.trim_end_matches('\n'), self.given_before);
                }
                markdown.into()
            }
        };
        (markdown, marks)
    }
}

/// The text with its references as code spans. Of a line that goes on, without the end that may become one.
fn mark_refs(line: &str, goes_on: bool) -> Cow<'_, str> {
    // A formula that is one line starts as one that ends in another.
    if !line.contains(['@', '#']) || line.starts_with("$$") {
        return line.into();
    }
    let mut spans = Vec::new();
    let mut around = Around::new(line);
    let mut end = line.len();
    let mut at = 0;
    while at < line.len() {
        let length = line[at..].find('`').unwrap_or(line.len() - at);
        let text = at..at + length;
        at = text.end;
        // The parser makes nodes of what is between emphasis, and the web reads each on its own.
        let mut start = text.start;
        for part in line[text.clone()].split('*') {
            let refs = find_refs(part).into_iter().map(|(range, _)| start + range.start..start + range.end);
            spans.extend(refs.filter(|span| around.is_plain(span)));
            start += part.len();
            if goes_on && start == line.len() {
                end = start - part.len() + pending(part).unwrap_or(part.len());
            }
            start += 1;
        }
        let quotes = line[at..].bytes().take_while(|byte| *byte == b'`').count();
        if quotes == 0 {
            break;
        }
        // To the end of the code, or of the line when it isn't closed yet.
        at += quotes;
        let mut runs = 0;
        let close = line[at..].bytes().enumerate().position(|(ix, byte)| {
            runs = if byte == b'`' { runs + 1 } else { 0 };
            runs == quotes && line.as_bytes().get(at + ix + 1) != Some(&b'`')
        });
        let Some(close) = close else { break };
        at += close + 1;
    }
    if spans.is_empty() {
        return line[..end].into();
    }
    let mut marked = String::with_capacity(line.len() + spans.len() * 4);
    let mut from = 0;
    for span in spans.into_iter().filter(|span| span.end <= end) {
        marked.push_str(&line[from..span.start]);
        marked.extend([REF_QUOTE, &line[span.clone()], REF_QUOTE]);
        from = span.end;
    }
    marked.push_str(&line[from..end]);
    marked.into()
}

/// What a place in a line is in, found going through the line once.
struct Around<'a> {
    line: &'a str,
    at: usize,
    /// Brackets that are open.
    brackets: usize,
    /// In a word with a link's target or a URL.
    in_url: bool,
    in_tag: bool,
}

impl<'a> Around<'a> {
    fn new(line: &'a str) -> Self {
        Self { line, at: 0, brackets: 0, in_url: false, in_tag: false }
    }

    fn move_to(&mut self, at: usize) {
        for (ix, char) in self.line[self.at..at].char_indices() {
            let rest = &self.line[self.at + ix..at];
            match char {
                '[' => self.brackets += 1,
                ']' => self.brackets = self.brackets.saturating_sub(1),
                '<' => self.in_tag = starts_tag(rest),
                '>' => self.in_tag = false,
                _ => {}
            }
            let is_url = || ["://", "www.", "]("].iter().any(|url| rest.starts_with(url));
            self.in_url = !char.is_whitespace() && (self.in_url || is_url());
        }
        self.at = at;
    }

    /// Whether what is there is text, not a part of a link, a URL, a tag or an entity. Places are asked for
    /// in their order.
    fn is_plain(&mut self, span: &Range<usize>) -> bool {
        self.move_to(span.start);
        let is_escaped =
            self.line[..span.start].ends_with(['\\', '&', '`']) || self.line[span.end..].starts_with('`');
        // A cell of a table ends at a bar, even in code.
        let is_whole = !self.line[span.clone()].contains(['`', '|']);
        self.brackets == 0 && !self.in_url && !self.in_tag && !is_escaped && is_whole
    }
}

/// Whether a tag may start with `text`, which can end within it.
fn starts_tag(text: &str) -> bool {
    let tag = &text[1..];
    let name = tag.strip_prefix('/').unwrap_or(tag);
    let length = name.bytes().take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'-').count();
    let ends = |after: char| matches!(after, '>' | '/') || after.is_whitespace();
    let is_tag = name.starts_with(|c: char| c.is_ascii_alphabetic());
    is_tag && name[length..].chars().next().is_none_or(ends) || tag.starts_with(['!', '?'])
}

/// The text with a backslash before each mark that may start emphasis when there were `MAX_MARKS` before it
/// in the paragraph. Of a text that goes on, without an end that may be one.
fn limit_marks<'a>(text: Cow<'a, str>, count: &mut usize, goes_on: bool) -> Cow<'a, str> {
    const MARKS: [char; 3] = ['*', '_', '~'];
    // What code, links, HTML and formulas start or end with: marks in them aren't, but which are in them
    // isn't known here.
    const OTHERS: [char; 10] = ['`', '[', ']', '<', '>', '$', '\\', '*', '_', '~'];
    let mut limited = String::new();
    let mut from = 0;
    let mut at = 0;
    while let Some(mark) = text[at..].find(MARKS).map(|mark| at + mark) {
        let byte = text.as_bytes()[mark];
        let end = mark + text[mark..].bytes().take_while(|other| *other == byte).count();
        at = end;
        let next = text[end..].chars().next();
        let is_in_word = byte == b'_' && text[..mark].ends_with(char::is_alphanumeric);
        let before = text[..mark].bytes().rev().take_while(|byte| *byte == b'\\').count();
        let starts = match next {
            _ if before % 2 == 1 => continue,
            Some(next) => !next.is_whitespace() && !(is_in_word && next.is_alphanumeric()),
            None => goes_on,
        };
        if !starts {
            continue;
        }
        // With its end right after it, it holds nothing that is emphasized, and is in nothing longer.
        let close = text[end..].find(OTHERS).map(|close| end + close).filter(|close| {
            let run = &text[mark..end];
            let after = text[*close..].strip_prefix(run).map(|after| after.chars().next());
            let ends = |c: char| c.is_whitespace() || c.is_ascii_punctuation() && !MARKS.contains(&c);
            run.len() <= 2
                && after.is_some_and(|after| after.is_none_or(ends))
                && !text[..*close].ends_with(char::is_whitespace)
        });
        if let Some(close) = close {
            at = close + (end - mark);
            continue;
        }
        let allowed = MAX_MARKS.saturating_sub(*count).min(end - mark);
        *count += allowed;
        if allowed == end - mark {
            continue;
        }
        limited.push_str(&text[from..mark + allowed]);
        from = end;
        if next.is_none() && goes_on {
            // More of it can say that it starts nothing.
            return limited.into();
        }
        for _ in mark + allowed..end {
            limited.extend(['\\', char::from(byte)]);
        }
    }
    if from == 0 {
        return text;
    }
    limited.push_str(&text[from..]);
    limited.into()
}

/// Where the reference starts that the end of `text` may be a part of.
fn pending(text: &str) -> Option<usize> {
    let line = text.match_indices('@').map(|(at, _)| at).filter(|at| can_start(text, *at)).find(|at| {
        let path = &text[rev_end(text, at + 1).unwrap_or(at + 1)..];
        match path.strip_prefix('"').map(|path| path.split_once('"')) {
            Some(None) => true,
            Some(Some((_, lines))) => lines.bytes().all(|byte| matches!(byte, b':' | b'-' | b'0'..=b'9')),
            None => !path.contains(char::is_whitespace),
        }
    });
    let pr = text.trim_end_matches(|c: char| c.is_ascii_digit());
    line.or_else(|| pr.ends_with('#').then(|| pr.len() - 1))
}

#[cfg(test)]
mod tests {
    use markdown::mdast::Node;

    use super::super::blocks::MAX_CONTAINERS;
    use super::super::blocks::tests::{Random, nodes, parse, rounds, shortest, within_text};
    use super::{Change, MAX_MARKS, Source};

    fn whole(text: &str) -> String {
        match Source::new(true).update(&text.to_owned().into(), false) {
            Change::Replace(markdown) => markdown,
            change => panic!("{change:?}"),
        }
    }

    /// What is given for a text that grows, a character at a time. It has to add up to its Markdown.
    #[track_caller]
    fn streamed(text: &str) {
        assert_eq!(given(text).as_deref(), Ok(&*whole(text)));
    }

    fn given(text: &str) -> Result<String, String> {
        let mut source = Source::new(true);
        let mut given = String::new();
        let ends = text.char_indices().map(|(at, _)| at).skip(1).map(|end| (end, true));
        for (end, streams) in ends.chain([(text.len(), true), (text.len(), false)]) {
            match source.update(&text[..end].to_owned().into(), streams) {
                Change::None => {}
                Change::Append(more) => given.push_str(&more),
                Change::Replace(_) if !given.is_empty() => {
                    return Err(format!("{:?} is no longer what was given", &text[..end]));
                }
                Change::Replace(markdown) => given = markdown,
            }
        }
        Ok(given)
    }

    /// The code and the HTML in a text, as the parser reads them.
    fn literal(markdown: &str) -> Option<Vec<String>> {
        let root = parse(markdown)?;
        let text = |node: &&Node| match node {
            Node::Code(code) => Some(format!("{:?} {}", code.lang, code.value)),
            Node::Math(math) => Some(math.value.clone()),
            Node::Html(html) if !within_text(&root, node) => Some(html.value.clone()),
            _ => None,
        };
        Some(nodes(&root).iter().filter_map(text).collect())
    }

    /// Texts at random that `fails` is true of, as short as can be.
    fn failing(make: impl Fn(&mut Random) -> String, fails: impl Fn(&str) -> bool) -> Vec<String> {
        let mut random = Random(0x9E37_79B9_7F4A_7C15);
        let failing = (0..rounds()).map(|_| make(&mut random)).filter(|text| fails(text));
        failing.take(8).map(|text| shortest(&text, &fails)).collect()
    }

    #[test]
    fn code_and_html_are_as_the_text_has_them() {
        let differs = |text: &str| {
            let normal = text.replace("\r\n", "\n").replace('\r', "\n");
            literal(&normal).zip(literal(&whole(text))).is_some_and(|(as_written, given)| as_written != given)
        };
        // Between a quote's mark and a line that starts with code, there is no place for a space.
        let make = |random: &mut Random| random.text().replace("@a.ts:3", "a @a.ts:3");
        assert_eq!(failing(make, differs), [""; 0]);
        // What a JSDoc or a docstring has in it, and lines that look like others.
        for code in [
            " * ```ts\n * a\n * ```\n#333 @a.ts:3  ",
            "    ```\n#333",
            "- ```\n> ```\n1. ```\n#1",
            "``\n~~~\n```x\n     ```\n#2",
        ] {
            assert_eq!(whole(&format!("```js\n{code}\n```\n#4")), format!("```js\n{code}\n```\n``#4``"));
            let item = |line: &str| if line.is_empty() { String::new() } else { format!("   {line}") };
            let quoted = code.lines().map(item).collect::<Vec<_>>().join("\n");
            assert_eq!(whole(&format!("1. ```js\n{quoted}\n   ```")), format!("1. ```js\n{quoted}\n   ```"));
        }
        assert_eq!(whole("```\n\t```\n#1"), "```\n\t```\n#1");
        // It ends with the item or the quote that it is in.
        assert_eq!(whole("- ```\n  #1\n#2"), "- ```\n  #1\n``#2``");
        assert_eq!(whole("> ```\n> #1\n#2"), "> ```\n> #1\n``#2``");
    }

    #[test]
    fn line_breaks_of_windows_are_line_breaks() {
        let text = "| a | b |\r\n|---|---|\r\n| 1 | #2 |\r\n\r\nOne\rtwo\r\n";
        assert_eq!(whole(text), whole(&text.replace("\r\n", "\n").replace('\r', "\n")));
        streamed(text);
        streamed("a\r");
    }

    #[test]
    fn a_row_that_starts_with_a_reference_is_in_the_table() {
        let markdown = whole("a | b\n---|---\n@a.ts:3 | c");
        let root = parse(&markdown).unwrap();
        assert_eq!(
            nodes(&root).iter().filter(|node| matches!(node, Node::TableRow(_))).count(),
            2,
            "{markdown}"
        );
    }

    #[test]
    fn a_long_line_is_read_once() {
        let line = "[a] @a.ts:3 <b> #4 ".repeat(50_000);
        let start = std::time::Instant::now();
        whole(&line);
        assert!(start.elapsed() < std::time::Duration::from_secs(5), "{:?}", start.elapsed());
    }

    #[test]
    fn any_text_that_grows_gives_growing_markdown() {
        let make = |random: &mut Random| random.text() + &random.nested();
        assert_eq!(failing(make, |text| given(text).as_deref() != Ok(&*whole(text))), [""; 0]);
    }

    /// How many quotes and items of lists are in each other at most.
    fn containers(root: &Node) -> usize {
        let mut open = vec![(root, 0)];
        let mut most = 0;
        while let Some((node, depth)) = open.pop() {
            let is_one =
                matches!(node, Node::Blockquote(_) | Node::ListItem(_) | Node::FootnoteDefinition(_));
            let depth = depth + usize::from(is_one);
            most = most.max(depth);
            open.extend(node.children().into_iter().flatten().map(|child| (child, depth)));
        }
        most
    }

    #[test]
    fn only_so_many_blocks_are_in_each_other() {
        let is_deep = |text: &str| parse(&whole(text)).is_some_and(|root| containers(&root) > MAX_CONTAINERS);
        assert_eq!(failing(Random::nested, is_deep), [""; 0]);
        // What is over that shows as it was written.
        let quotes = |count| "> ".repeat(count) + "a";
        assert_eq!(whole(&quotes(MAX_CONTAINERS)), quotes(MAX_CONTAINERS));
        let text = whole(&quotes(MAX_CONTAINERS + 2));
        assert_eq!(text, "> ".repeat(MAX_CONTAINERS) + "\\> > a");
        // A rule, however long, and code are what they are.
        for text in ["- ".repeat(50), format!("```\n{}\n```", quotes(50))] {
            assert_eq!(whole(&text), text);
        }
    }

    #[test]
    fn lines_break_where_the_text_does() {
        assert_eq!(whole("1\n2\n3"), "1  \n2  \n3");
        assert_eq!(whole("a\\\nb\n\nc\r\nd"), "a\\\nb  \n\nc  \nd");
        for literal in [
            "```ts\na\nb\n```",
            "- ~~~\n  a\n  ~~~",
            "> ```\n> a\n> ```",
            "\n    code\n    more",
            "<div>\na\n</div>",
        ] {
            assert_eq!(whole(literal), literal);
        }
        assert_eq!(whole("```\na\n```\nb\nc"), "```\na\n```\nb  \nc");
        assert_eq!(whole("````\n```\na\n````\nb\nc"), "````\n```\na\n````\nb  \nc");
        // Of an item, though indented.
        assert_eq!(whole("- a\n\n    b\n    c"), "- a  \n\n    b  \n    c");
        assert_eq!(whole("<https://a.example>\nb"), "<https://a.example>  \nb");
    }

    #[test]
    fn references_are_code_spans() {
        for (text, markdown) in [
            ("See @src/a.ts:3, and @b.ts:4-5.", "See ``@src/a.ts:3``, and ``@b.ts:4-5``."),
            ("Fixed in #12 (#7)", "Fixed in ``#12`` (``#7``)"),
            ("**@a.ts:3** and *see @c.ts:6*", "**``@a.ts:3``** and *see ``@c.ts:6``*"),
            ("| @a.ts:3 | #4 |", "| ``@a.ts:3`` | ``#4`` |"),
            ("- @a.ts:3", "- ``@a.ts:3``"),
            ("`a` @a.ts:3 `b` #4", "`a` ``@a.ts:3`` `b` ``#4``"),
            ("[x] #4 [#5](u)", "[x] ``#4`` [#5](u)"),
        ] {
            assert_eq!(whole(text), markdown);
        }
        for text in [
            "`@a.ts:3` and `see #4`",
            "``a ` #4`` `#5",
            "[@d.ts:7](https://x.example) [see #4](u)",
            "https://x.example/issues/5#12 [a](#12) [b](c.md#12) &#12; \\#12",
            "a <a href=\"#12\">b</a>",
            "```\n@e.ts:8 #4\n```",
            "\n    #4 @a.ts:3",
            "# Title",
        ] {
            assert_eq!(whole(text), text);
        }
        let mut plain = Source::new(false);
        assert_eq!(plain.update(&"See #12".into(), false), Change::Replace("See #12".into()));
    }

    #[test]
    fn only_so_much_emphasis_is_in_a_paragraph() {
        // Closed right away, it doesn't count.
        let closed = "**bold** and _more_, `a_b*` snake_case_name 2 * 3\n".repeat(400);
        assert_eq!(whole(&closed).matches('\\').count(), 0);
        let open = "**a ".repeat(300);
        let limited = "**a ".repeat(MAX_MARKS / 2) + &"\\*\\*a ".repeat(300 - MAX_MARKS / 2);
        assert_eq!(whole(&open), limited);
        // Another paragraph starts over, a line in it doesn't.
        assert_eq!(whole(&format!("{open}\n\n**b")), format!("{limited}  \n\n**b"));
        assert!(whole(&format!("{open}\n**b")).ends_with("\\*\\*b"));
        streamed(&(open + "\n__b_c** \\*d*** *"));
    }

    #[test]
    fn a_growing_text_gives_growing_markdown() {
        streamed(
            "See @src/app.ts:12-14, @\"my dir/a b.ts\":4 and @abc1234:./x.ts:5.\nThen #1234 and @someone, a#9 end @a.ts:7",
        );
        streamed(
            "# 1\n\n- **@a.ts:3**\n  `x @b.ts:4` ``y ` #5`` #6\n\n    - #7\n\n```ts\n@c.ts:8 #9\n```\nb\n#10",
        );
        streamed(
            "a\n<br>\n#4\n\n<https://a.example/#5> #6\n\n> ```\n> #7\n> ```\n> #8\n\n    code #9\n\n~~~ #1\n~~~\n",
        );
        streamed("1. a\n\n   ```sh\n   # 1\n   ```\n\n2. b `` c\n@\"unclosed #4\n#5`");
    }

    #[test]
    fn a_reference_is_held_back_until_it_is_complete() {
        let mut source = Source::new(true);
        let mut update = |text: &str, streams| source.update(&text.to_owned().into(), streams);
        assert_eq!(update("See @a.ts:1", true), Change::Replace("See ".into()));
        assert_eq!(update("See @a.ts:12", true), Change::None);
        assert_eq!(update("See @a.ts:12 a", true), Change::Append("``@a.ts:12`` a".into()));
        assert_eq!(update("See @a.ts:12 and #1", true), Change::Append("nd ".into()));
        assert_eq!(update("See @a.ts:12 and #1", false), Change::Append("``#1``".into()));
        assert_eq!(update("See @a.ts:12 and #1", false), Change::None);
        // It was taken for complete.
        assert_eq!(
            update("See @a.ts:12 and #12", false),
            Change::Replace("See ``@a.ts:12`` and ``#12``".into())
        );
        assert_eq!(update("Other", false), Change::Replace("Other".into()));
        assert_eq!(update("Other text", false), Change::Append(" text".into()));
    }

    #[test]
    fn knows_the_code_that_is_open_and_the_definitions() {
        let mut source = Source::new(true);
        let mut update = |text: &str| {
            source.update(&text.to_owned().into(), true);
            (source.open_code(), source.has_definitions())
        };
        assert_eq!(update("a\n\n```ts\nb"), (Some(5), false));
        assert_eq!(update("a\n\n```ts\nb\n```\n"), (None, false));
        assert_eq!(update("a\n\n```ts\nb\n```\n> [1]: https://x.example"), (None, true));
        assert_eq!(update("a\n\n```ts\nb\n```\n> [1]: https://x.example\n\nb"), (None, true));
    }
}
