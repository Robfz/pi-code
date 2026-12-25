//! The Markdown that `TextView` is given for a text: the same, but for two things that its extensions
//! can't do, as they only see the nodes that the parser makes.
//!
//! - A line break in a paragraph is kept, as pi's TUI and the web client do: two spaces before it make it
//!   a hard one.
//! - A reference (`refs`) becomes a code span, which `inline.rs` draws as a chip. Where this module takes
//!   for text what the parser takes for code, that shows as backticks around it and nothing worse.
//!
//! A text that grows gives Markdown that grows: only its last line is read again, and what was given for
//! it stands. For that, a word that may become a reference is held back until it is complete.

use std::borrow::Cow;

use gpui_kit::SharedString;
use pi_code_client::refs::{can_start, find_refs, rev_end};

/// The code span of a reference: the quotes tell it from one that the text has.
pub const REF_QUOTE: &str = "``";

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
            let end = rest.find('\n');
            let line = &rest[..end.unwrap_or(rest.len())];
            let markdown = self.convert(line, end.is_some(), streams);
            more.push_str(&markdown[self.given..]);
            if end.is_none() {
                self.given = markdown.len();
                self.is_final = !streams && self.convert(line, false, true) != markdown;
                break;
            }
            self.blocks.end_line(line, self.given_before);
            self.given_before += markdown.len();
            self.given = 0;
            self.line += line.len() + 1;
        }
        match (extends, more.is_empty()) {
            (false, _) => Change::Replace(more),
            (true, false) => Change::Append(more),
            (true, true) => Change::None,
        }
    }

    /// Where the code block starts, in the Markdown, that no fence has closed yet.
    pub fn open_code(&self) -> Option<usize> {
        self.blocks.fence.as_ref().map(|fence| fence.start)
    }

    /// Whether the text defines links or footnotes: only parsed whole does the Markdown before them know.
    pub fn has_definitions(&self) -> bool {
        self.blocks.has_definitions || self.blocks.defines(&self.text[self.line..])
    }

    /// The Markdown of a line, which more follows if it hasn't `ended` and the text `streams`.
    fn convert<'a>(&self, line: &'a str, ended: bool, streams: bool) -> Cow<'a, str> {
        let is_literal = self.blocks.is_literal(line);
        let markdown = match self.refs && !is_literal {
            true => mark_refs(line, !ended && streams),
            false => line.into(),
        };
        if !ended {
            return markdown;
        }
        let text = line.trim_end();
        let breaks = !is_literal && !text.is_empty() && !text.ends_with('\\');
        format!("{markdown}{}\n", if breaks { "  " } else { "" }).into()
    }
}

/// The blocks that the lines read so far leave open, as far as it matters here.
#[derive(Default)]
struct Blocks {
    fence: Option<Fence>,
    /// In HTML, which ends at a blank line.
    in_html: bool,
    /// Indented lines are of a list's item, rather than code.
    in_list: bool,
    /// After a blank line, or indented code.
    can_be_code: bool,
    has_definitions: bool,
}

struct Fence {
    /// Its characters, all the same.
    quotes: String,
    start: usize,
}

impl Blocks {
    /// Whether the line isn't text but code or HTML, or a fence.
    fn is_literal(&self, line: &str) -> bool {
        let (content, _) = strip_containers(line);
        self.fence.is_some()
            || self.in_html
            || self.is_indented_code(line)
            || starts_html(content)
            || fence_quotes(content).is_some()
    }

    fn defines(&self, line: &str) -> bool {
        let (content, _) = strip_containers(line);
        !self.is_literal(line) && content.starts_with('[') && content.contains("]:")
    }

    fn is_indented_code(&self, line: &str) -> bool {
        self.can_be_code && !self.in_list && is_indented(line)
    }

    /// Takes in a line, whose Markdown starts at `start`.
    fn end_line(&mut self, line: &str, start: usize) {
        let (content, is_item) = strip_containers(line);
        let is_blank = line.trim().is_empty();
        if let Some(fence) = &self.fence {
            // That it ends with the quote or the item it is in isn't told: it is always closed.
            if content
                .trim_end()
                .strip_prefix(&*fence.quotes)
                .is_some_and(|more| more.bytes().all(|byte| byte == fence.quotes.as_bytes()[0]))
            {
                self.fence = None;
            }
            self.can_be_code = true;
            return;
        }
        if self.in_html {
            self.in_html = !is_blank;
            self.can_be_code = is_blank;
            return;
        }
        let is_code = self.is_indented_code(line);
        if !is_blank && !is_code {
            self.in_list = is_item || self.in_list && (line.starts_with([' ', '\t']) || !self.can_be_code);
        }
        self.can_be_code = is_blank || is_code || content.starts_with('#');
        if is_code {
            return;
        }
        self.has_definitions |= self.defines(line);
        match fence_quotes(content) {
            Some(quotes) => self.fence = Some(Fence { quotes: quotes.to_owned(), start }),
            None => self.in_html = starts_html(content),
        }
    }
}

fn is_indented(line: &str) -> bool {
    line.starts_with("    ") || line.starts_with('\t')
}

/// What is in the line inside of its quotes and list items, and whether an item starts in it.
fn strip_containers(line: &str) -> (&str, bool) {
    let mut content = line.trim_start();
    let mut is_item = false;
    loop {
        let digits = content.bytes().take(9).take_while(u8::is_ascii_digit).count();
        let marker = match content[digits..].bytes().next() {
            Some(b'>') if digits == 0 => {
                content = content[1..].trim_start();
                continue;
            }
            Some(b'-' | b'*' | b'+') if digits == 0 => 1,
            Some(b'.' | b')') if digits > 0 => digits + 1,
            _ => return (content, is_item),
        };
        if !content[marker..].starts_with([' ', '\t']) {
            return (content, is_item);
        }
        content = content[marker..].trim_start();
        is_item = true;
    }
}

/// The quotes that open a fenced code block, or that may once the line is complete.
fn fence_quotes(content: &str) -> Option<&str> {
    let quote = content.chars().next().filter(|char| matches!(char, '`' | '~'))?;
    let length = content.len() - content.trim_start_matches(quote).len();
    // In backticks, it is a code span.
    let is_code = quote == '`' && content[length..].contains('`');
    (length >= 3 && !is_code).then(|| &content[..length])
}

fn starts_html(content: &str) -> bool {
    let Some(tag) = content.strip_prefix('<') else { return false };
    let name = tag.strip_prefix('/').unwrap_or(tag);
    let length = name.bytes().take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'-').count();
    let is_tag = name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name[length..]
            .chars()
            .next()
            .is_none_or(|after| matches!(after, '>' | '/') || after.is_whitespace());
    is_tag || tag.starts_with(['!', '?'])
}

/// The line with its references as code spans. Of a line that goes on, without the end that may become one.
fn mark_refs(line: &str, goes_on: bool) -> Cow<'_, str> {
    if !line.contains(['@', '#']) {
        return line.into();
    }
    let mut spans = Vec::new();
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
            spans.extend(refs.filter(|span| is_plain(line, span.start, span.end)));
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

/// Whether what is there in the line is text, not a part of a link, a URL, a tag or an entity.
fn is_plain(line: &str, start: usize, end: usize) -> bool {
    let before = &line[..start];
    let word = before.rsplit(char::is_whitespace).next().unwrap_or_default();
    let is_in_url = ["://", "www.", "]("].iter().any(|url| word.contains(url));
    let is_in_tag =
        before.rfind('<').is_some_and(|tag| starts_html(&before[tag..]) && !before[tag..].contains('>'));
    let brackets = before.bytes().fold(0, |open, byte| match byte {
        b'[' => open + 1,
        b']' => (open - 1).max(0),
        _ => open,
    });
    let is_escaped = before.ends_with(['\\', '&', '`']) || line[end..].starts_with('`');
    // A cell of a table ends at a bar, even in code.
    brackets == 0 && !is_in_url && !is_in_tag && !is_escaped && !line[start..end].contains(['`', '|'])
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
    use super::{Change, Source};

    fn whole(text: &str) -> String {
        match Source::new(true).update(&text.to_owned().into(), false) {
            Change::Replace(markdown) => markdown,
            change => panic!("{change:?}"),
        }
    }

    /// Whether what is given for a text that grows, a character at a time, adds up to its Markdown.
    #[track_caller]
    fn streamed(text: &str) {
        let mut source = Source::new(true);
        let mut given = String::new();
        let ends = text.char_indices().map(|(at, _)| at).skip(1).map(|end| (end, true));
        for (end, streams) in ends.chain([(text.len(), true), (text.len(), false)]) {
            match source.update(&text[..end].to_owned().into(), streams) {
                Change::None => {}
                Change::Append(more) => given.push_str(&more),
                Change::Replace(markdown) => {
                    assert_eq!(given, "", "{:?} is no longer what was given", &text[..end]);
                    given = markdown;
                }
            }
        }
        assert_eq!(given, whole(text));
    }

    #[test]
    fn lines_break_where_the_text_does() {
        assert_eq!(whole("1\n2\n3"), "1  \n2  \n3");
        assert_eq!(whole("a\\\nb\n\nc\r\nd"), "a\\\nb  \n\nc\r  \nd");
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
