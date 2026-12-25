//! The blocks of Markdown, line by line, as CommonMark's first phase finds them: which quotes, items and
//! footnotes a line is in, and whether it is text, code or HTML. `source.rs` changes text, and must leave
//! code as it is, so this has to agree with the kit's parser, also where that reads a text in another way
//! than CommonMark. The tests compare the two.

/// The width of a tab stop.
const TAB: usize = 4;
/// The most quotes, items and footnotes in each other. The parser and the kit call themselves for each,
/// and the threads they run on have 512 KB of stack.
pub const MAX_CONTAINERS: usize = 20;

/// What a line of the source is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Blank,
    /// Text of a paragraph, a heading or a table.
    Text,
    /// Code, its fences, or HTML: nothing in it may be changed.
    Literal,
}

/// How a line is read.
#[derive(Debug)]
pub struct Line {
    pub kind: Kind,
    /// Where it starts inside of its containers, in bytes.
    pub content: usize,
    /// Where a marker is that would open a container too many: a backslash there makes it text.
    pub escape: Option<usize>,
    /// Where such a marker may be once the line goes on: a row of them can still become a rule.
    pub undecided: Option<usize>,
    /// Whether it goes on with the paragraph of the line before.
    pub goes_on: bool,
}

#[derive(Clone, Copy, Debug)]
enum Container {
    Quote,
    Item {
        /// How far in its lines are.
        indent: usize,
        /// It has nothing but its marker so far.
        is_empty: bool,
    },
    Footnote,
}

/// What the last line left open inside of the containers.
#[derive(Clone, Copy, Debug, Default)]
enum Leaf {
    #[default]
    None,
    /// The number of cells in its last line, if that is the head of a table.
    Paragraph(usize),
    Table,
    /// The line under a heading, after which the parser takes another for one.
    Underline,
    Fence {
        quote: u8,
        length: usize,
        start: usize,
    },
    Html(HtmlEnd),
}

/// What ends HTML.
#[derive(Clone, Copy, Debug)]
enum HtmlEnd {
    BlankLine,
    /// Any of these in a line, in small letters.
    Text(&'static [&'static str]),
}

/// The blocks that the lines read so far leave open.
#[derive(Clone, Default)]
pub struct Blocks {
    containers: Vec<Container>,
    leaf: Leaf,
    /// In a paragraph, where less can start than elsewhere: containers, and what is in them.
    interrupts: bool,
    interrupts_leaf: bool,
    /// The last line can be the head of a table and ends with a bar.
    ends_with_bar: bool,
    was_lazy: bool,
    /// The parser takes the next tag for a closing one: it does after such a line that is no head.
    misreads_tag: bool,
    has_definitions: bool,
}

impl Blocks {
    /// Where the code block starts that no fence has closed yet, as given to `read`.
    pub fn open_code(&self) -> Option<usize> {
        match self.leaf {
            Leaf::Fence { start, .. } => Some(start),
            _ => None,
        }
    }

    /// Whether a line defined a link or a footnote.
    pub fn has_definitions(&self) -> bool {
        self.has_definitions
    }

    /// Takes in the next line, whose Markdown starts at `start`.
    pub fn read(&mut self, line: &str, start: usize) -> Line {
        let mut at = Cursor { line, at: 0, column: 0, in_tab: 0 };
        let open = self.containers.len();
        let mut inside = 0;
        while inside < open && self.containers[inside].goes_on(&mut at) {
            inside += 1;
        }
        let is_whole = inside == open;
        let is_concrete = matches!(self.leaf, Leaf::Fence { .. } | Leaf::Html(_));
        let mut escape = None;
        let mut depth = inside;
        while !(is_whole && depth == open && is_concrete) {
            let mut after = at;
            let interrupts = self.interrupts && depth == self.containers.len();
            let Some((container, marker)) = Container::open(&mut after, interrupts) else { break };
            if depth == MAX_CONTAINERS {
                escape = Some(marker);
                break;
            }
            if depth == inside {
                self.leave(inside, Leaf::None);
            }
            self.has_definitions |= matches!(container, Container::Footnote);
            self.containers.push(container);
            depth += 1;
            at = after;
        }
        let is_lazy = depth < self.containers.len();
        let is_pierced = depth > inside && (is_whole || self.was_lazy);
        self.was_lazy = is_lazy;
        self.misreads_tag |= std::mem::take(&mut self.ends_with_bar) && (is_pierced || is_lazy);
        let was_in_text = matches!(self.leaf, Leaf::Paragraph(_) | Leaf::Underline);
        let kind = self.read_leaf(at, depth, start, escape.is_some());
        let goes_on = was_in_text && depth == inside && matches!(self.leaf, Leaf::Paragraph(_));
        let undecided = nth_marker(at.rest(), MAX_CONTAINERS - depth).filter(|_| kind == Kind::Text);
        let undecided = undecided.map(|marker| at.at + marker);
        Line { kind, content: at.at, escape, undecided, goes_on }
    }

    /// Reads what is inside of the containers, the first `inside` of which the line is in. When it `is_text`,
    /// it starts nothing.
    fn read_leaf(&mut self, at: Cursor, inside: usize, start: usize, is_text: bool) -> Kind {
        let is_lazy = inside < self.containers.len();
        let is_blank = at.is_blank();
        let mut text = at;
        let is_indented = text.spaces(TAB) == TAB;
        let text = text.rest();
        match self.leaf {
            Leaf::Fence { quote, length, .. } if !is_lazy => {
                let run = run_length(text, quote);
                if !is_indented && run >= length && self::is_blank(&text[run..]) {
                    self.end();
                }
                return Kind::Literal;
            }
            Leaf::Html(end) if !is_lazy => {
                if end.is_in(at.rest()) {
                    self.end();
                }
                return if is_blank { Kind::Blank } else { Kind::Literal };
            }
            _ => {}
        }
        if is_blank {
            self.leave(inside, Leaf::None);
            self.end();
            return Kind::Blank;
        }
        // A line can go on with a paragraph without the marks of what that is in.
        let goes_on = matches!(self.leaf, Leaf::Paragraph(_) | Leaf::Underline);
        let is_plain = is_text || is_indented;
        if goes_on && !is_lazy && !is_plain && is_underline(text) {
            self.end();
            self.leaf = Leaf::Underline;
            return Kind::Text;
        }
        let starts = |leaf| (leaf, Kind::Literal);
        let begun = match () {
            () if is_text => None,
            () if is_indented => (!self.interrupts_leaf).then(|| starts(Leaf::None)),
            () if is_heading(text) || is_rule(text) => Some((Leaf::None, Kind::Text)),
            () => {
                let code = fence(text).map(|(quote, length)| Leaf::Fence { quote, length, start });
                let html = || {
                    let end = html(text, self.interrupts_leaf && !is_lazy, &mut self.misreads_tag)?;
                    Some(if end.is_in(text) { Leaf::None } else { Leaf::Html(end) })
                };
                code.or_else(html).map(starts)
            }
        };
        if let Some((leaf, kind)) = begun {
            self.end();
            self.leave(inside, leaf);
            return kind;
        }
        let was_table = matches!(self.leaf, Leaf::Table);
        let leaves = is_lazy && !goes_on;
        if leaves {
            self.leave(inside, Leaf::None);
        }
        // With these at its start, the parser takes a line for text before it looks for a table.
        let can_be_row = !at.rest().starts_with(['#', '$', '`', '~', '*', '_', 'e', 'i', '{']);
        match self.leaf {
            Leaf::Table if can_be_row => {}
            Leaf::Paragraph(cells) if !is_lazy && !is_plain && is_table(text, cells) => {
                self.end();
                self.leaf = Leaf::Table;
            }
            _ => {
                self.has_definitions |= !goes_on && text.starts_with('[') && text.contains("]:");
                let mut cells = 0;
                // Right after a table, a line outside of what that is in isn't tried as the head of another.
                if can_be_row && !is_indented && !was_table {
                    (cells, self.ends_with_bar) = self::cells(text, std::mem::take(&mut self.misreads_tag));
                    self.ends_with_bar &= cells > 0;
                }
                self.leaf = Leaf::Paragraph(cells);
                self.interrupts = !leaves;
                self.interrupts_leaf = !leaves || cells > 0;
            }
        }
        Kind::Text
    }

    /// Closes all but the first `inside` containers, and leaves `leaf` open there.
    fn leave(&mut self, inside: usize, leaf: Leaf) {
        let stays = inside == self.containers.len();
        self.interrupts &= stays;
        self.interrupts_leaf &= stays;
        self.containers.truncate(inside);
        self.leaf = leaf;
    }

    /// Closes what is open inside of the containers.
    fn end(&mut self) {
        self.leaf = Leaf::None;
        self.interrupts = false;
        self.interrupts_leaf = false;
    }
}

impl Container {
    /// Whether the line at the cursor goes on inside of it, and moves the cursor there.
    fn goes_on(&mut self, at: &mut Cursor) -> bool {
        let is_blank = at.is_blank();
        match self {
            Self::Quote => at.quote(),
            Self::Item { is_empty: true, .. } if is_blank => false,
            Self::Item { indent, is_empty } => {
                *is_empty &= is_blank;
                at.indent(*indent) || is_blank
            }
            Self::Footnote => at.indent(TAB) || is_blank,
        }
    }

    /// The container that opens at the cursor, which moves inside of it, and where the byte is that makes
    /// its marker one.
    fn open(at: &mut Cursor, interrupts: bool) -> Option<(Self, usize)> {
        let start = *at;
        if at.quote() {
            return Some((Self::Quote, start.at + start.rest().find('>')?));
        }
        *at = start;
        at.spaces(TAB - 1);
        let text = at.rest();
        if let Some(length) = footnote_marker(text) {
            at.skip(length);
            let marker = at.at - 1;
            at.spaces(usize::MAX);
            return Some((Self::Footnote, marker));
        }
        let digits = text.bytes().take_while(u8::is_ascii_digit).count();
        let has_marker = match text.as_bytes().get(digits)? {
            b'-' | b'*' | b'+' if digits == 0 => !is_rule(text),
            // One in a paragraph that starts with another number is text.
            b'.' | b')' => (1..10).contains(&digits) && !(interrupts && &text[..digits] != "1"),
            _ => false,
        };
        if !has_marker {
            return None;
        }
        let marker = at.at + digits;
        at.skip(digits + 1);
        if at.is_blank() {
            let item = Self::Item { indent: at.length_from(&start) + 1, is_empty: true };
            return (!interrupts).then_some((item, marker));
        }
        let mut inside = *at;
        match inside.spaces(TAB + 1) {
            0 => return None,
            1..=TAB => *at = inside,
            // What follows is indented code.
            _ => {
                at.spaces(1);
            }
        }
        Some((Self::Item { indent: at.length_from(&start), is_empty: false }, marker))
    }
}

/// A place in a line, by bytes and by columns: a tab can be partly in a container and partly inside of it.
#[derive(Clone, Copy)]
struct Cursor<'a> {
    line: &'a str,
    at: usize,
    column: usize,
    /// How many columns it is into the tab there.
    in_tab: usize,
}

impl<'a> Cursor<'a> {
    fn rest(&self) -> &'a str {
        &self.line[self.at..]
    }

    fn is_blank(&self) -> bool {
        is_blank(self.rest())
    }

    /// Moves over up to `max` columns of space, and says how many there were.
    fn spaces(&mut self, max: usize) -> usize {
        let start = self.column;
        while self.column - start < max {
            let is_tab = match self.line.as_bytes().get(self.at) {
                Some(b' ') => false,
                Some(b'\t') => true,
                _ => break,
            };
            self.column += 1;
            if is_tab && !self.column.is_multiple_of(TAB) {
                self.in_tab += 1;
            } else {
                self.at += 1;
                self.in_tab = 0;
            }
        }
        self.column - start
    }

    /// The length of what is between `start` and here, as the parser counts it: of the tabs, only one that
    /// ends or starts in it by its columns.
    fn length_from(&self, start: &Self) -> usize {
        let before = if start.in_tab > 0 { TAB - start.in_tab - 1 } else { 0 };
        self.at - start.at + before + self.in_tab
    }

    /// Moves over exactly this many columns of space, if they are there.
    fn indent(&mut self, columns: usize) -> bool {
        let start = *self;
        let is_there = self.spaces(columns) == columns;
        if !is_there && !self.is_blank() {
            *self = start;
        }
        is_there
    }

    /// Moves over text without spaces.
    fn skip(&mut self, length: usize) {
        self.at += length;
        self.column += length;
    }

    /// Moves over the mark of a quote, if it is there.
    fn quote(&mut self) -> bool {
        let start = *self;
        self.spaces(TAB - 1);
        if !self.rest().starts_with('>') {
            *self = start;
            return false;
        }
        self.skip(1);
        self.spaces(1);
        true
    }
}

fn is_blank(text: &str) -> bool {
    text.bytes().all(|byte| matches!(byte, b' ' | b'\t'))
}

fn run_length(text: &str, byte: u8) -> usize {
    text.bytes().take_while(|other| *other == byte).count()
}

/// The character and the length of the fence that opens in `text`, of code or of a formula.
fn fence(text: &str) -> Option<(u8, usize)> {
    let quote = *text.as_bytes().first().filter(|byte| b"`~$".contains(byte))?;
    let length = run_length(text, quote);
    let is_long = length >= if quote == b'$' { 2 } else { 3 };
    // With more of them in the line, it is code within text.
    (is_long && (quote == b'~' || !text.as_bytes()[length..].contains(&quote))).then_some((quote, length))
}

fn is_heading(text: &str) -> bool {
    let level = run_length(text, b'#');
    (1..=6).contains(&level) && matches!(text.as_bytes().get(level), None | Some(b' ' | b'\t'))
}

/// Where the marker `n` of a list is, from 0, in a text that has nothing else.
fn nth_marker(text: &str, n: usize) -> Option<usize> {
    let start = text.len() - text.trim_start_matches([' ', '\t']).len();
    let digits = text[start..].bytes().take_while(u8::is_ascii_digit).count();
    let is_marker = |(_, byte): &(usize, u8)| match digits {
        0 => b"-+*".contains(byte),
        _ => b".)".contains(byte),
    };
    let mut rest = text.bytes().enumerate().skip(start + digits).filter(|(_, byte)| !b" \t".contains(byte));
    if !rest.clone().all(|byte| is_marker(&byte)) {
        return None;
    }
    rest.nth(n).map(|(at, _)| at)
}

/// Whether it is a line across, of at least three of the same character.
fn is_rule(text: &str) -> bool {
    let Some(mark) = text.bytes().next().filter(|byte| b"*-_".contains(byte)) else { return false };
    text.bytes().all(|byte| byte == mark || matches!(byte, b' ' | b'\t'))
        && text.bytes().filter(|byte| *byte == mark).count() >= 3
}

/// Whether it makes a heading of the paragraph above it.
fn is_underline(text: &str) -> bool {
    let Some(mark) = text.bytes().next().filter(|byte| b"=-".contains(byte)) else { return false };
    is_blank(&text[run_length(text, mark)..])
}

/// How many cells a line has as the head of a table, or 0, and whether it ends with a bar.
fn cells(text: &str, misreads: bool) -> (usize, bool) {
    let mut bytes = text.bytes().peekable();
    let mut after_bar = !text.starts_with('|') || misreads;
    let (mut cells, mut marks) = (0, usize::from(!text.starts_with('|')));
    while let Some(byte) = bytes.next() {
        if matches!(byte, b' ' | b'\t') {
            continue;
        }
        marks += 1;
        cells += usize::from(std::mem::take(&mut after_bar));
        if byte == b'|' {
            after_bar = true;
            continue;
        }
        let mut last = byte;
        while let Some(byte) =
            bytes.next_if(|byte| !matches!(byte, b' ' | b'\t' | b'|') || last == b'\\' && *byte == b'|')
        {
            // An escaped backslash escapes nothing.
            last = if last == b'\\' && byte == b'\\' { b' ' } else { byte };
        }
    }
    (if marks > 1 { cells } else { 0 }, after_bar)
}

/// Whether it is the line between the head of a table with as many cells and its rows.
fn is_table(text: &str, head: usize) -> bool {
    let text = text.trim_end_matches([' ', '\t']);
    let has_bar = text.contains([':', '|']);
    let row = text.strip_prefix('|').unwrap_or(text);
    let row = row.strip_suffix('|').unwrap_or(row);
    let is_cell = |cell: &str| {
        let cell = cell.trim_matches([' ', '\t']);
        let line = cell.strip_prefix(':').unwrap_or(cell);
        let line = line.strip_suffix(':').unwrap_or(line);
        !line.is_empty() && line.bytes().all(|byte| byte == b'-')
    };
    has_bar && head == row.split('|').count() && row.split('|').all(is_cell)
}

/// The length of a footnote's `[^label]:`.
fn footnote_marker(text: &str) -> Option<usize> {
    let label = text.strip_prefix("[^")?;
    let mut bytes = label.bytes().enumerate();
    let end = loop {
        match bytes.next()? {
            (at, b']') => break at,
            (_, b' ' | b'\t' | b'[') => return None,
            (at, b'\\') if matches!(label.as_bytes().get(at + 1), Some(b'[' | b'\\' | b']')) => {
                bytes.next();
            }
            _ => {}
        }
    };
    ((1..1000).contains(&end) && label[end + 1..].starts_with(':')).then_some("[^".len() + end + "]:".len())
}

impl HtmlEnd {
    fn is_in(self, line: &str) -> bool {
        match self {
            Self::BlankLine => is_blank(line),
            Self::Text(ends) => {
                let line = line.to_ascii_lowercase();
                ends.iter().any(|end| line.contains(end))
            }
        }
    }
}

/// What ends the HTML that starts with `text`, if it does. The parser can misread its tag as a closing one.
fn html(text: &str, interrupts: bool, misreads: &mut bool) -> Option<HtmlEnd> {
    let tag = text.strip_prefix('<')?;
    if let Some(after) = tag.strip_prefix('!') {
        return match after.as_bytes().first()? {
            b'-' if after.starts_with("--") => Some(HtmlEnd::Text(&["-->"])),
            b'[' if after.starts_with("[CDATA[") => Some(HtmlEnd::Text(&["]]>"])),
            byte if byte.is_ascii_alphabetic() => Some(HtmlEnd::Text(&[">"])),
            _ => None,
        };
    }
    if tag.starts_with('?') {
        return Some(HtmlEnd::Text(&["?>"]));
    }
    let (closes, tag) = tag.strip_prefix('/').map_or((false, tag), |tag| (true, tag));
    let length = tag.bytes().take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'-').count();
    if !tag.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    let closes = closes | std::mem::take(misreads);
    let (name, after) = (tag[..length].to_ascii_lowercase(), &tag[length..]);
    let ends = matches!(after.as_bytes().first(), None | Some(b' ' | b'\t' | b'>' | b'/'));
    if !ends {
        return None;
    }
    let is_slash = after.starts_with('/');
    if !closes && !is_slash && ["pre", "script", "style", "textarea"].contains(&&*name) {
        return Some(HtmlEnd::Text(&["</pre>", "</script>", "</style>", "</textarea>"]));
    }
    if BLOCK_TAGS.contains(&&*name) {
        return (!is_slash || after.starts_with("/>")).then_some(HtmlEnd::BlankLine);
    }
    // Another tag alone in its line.
    let end =
        if closes { after.trim_start_matches([' ', '\t']).strip_prefix('>') } else { attributes(after) };
    (!interrupts && end.is_some_and(is_blank)).then_some(HtmlEnd::BlankLine)
}

/// What follows an opening tag, after its attributes and its `>`.
fn attributes(mut text: &str) -> Option<&str> {
    const SPACE: [char; 2] = [' ', '\t'];
    let mut can_start = true;
    loop {
        let rest = text.trim_start_matches(SPACE);
        can_start |= rest.len() < text.len();
        if let Some(rest) = rest.strip_prefix('>') {
            return Some(rest);
        }
        if let Some(rest) = rest.strip_prefix('/') {
            return rest.strip_prefix('>');
        }
        let is_name = |byte: u8| byte.is_ascii_alphanumeric() || b"-.:_".contains(&byte);
        let length = rest.bytes().take_while(|byte| is_name(*byte)).count();
        if length == 0 || rest.starts_with(['-', '.']) || !can_start {
            return None;
        }
        text = &rest[length..];
        can_start = false;
        if let Some(value) = text.trim_start_matches(SPACE).strip_prefix('=') {
            let value = value.trim_start_matches(SPACE);
            text = match value.strip_prefix(['"', '\'']) {
                Some(quoted) => &quoted[quoted.find(value.chars().next()?)? + 1..],
                None => {
                    let length = value.find([' ', '\t', '"', '\'', '/', '<', '=', '>', '`']);
                    let length = length.unwrap_or(value.len());
                    if length == 0 {
                        return None;
                    }
                    &value[length..]
                }
            };
        }
    }
}

const BLOCK_TAGS: [&str; 62] = [
    "address",
    "article",
    "aside",
    "base",
    "basefont",
    "blockquote",
    "body",
    "caption",
    "center",
    "col",
    "colgroup",
    "dd",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "frame",
    "frameset",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "header",
    "hr",
    "html",
    "iframe",
    "legend",
    "li",
    "link",
    "main",
    "menu",
    "menuitem",
    "nav",
    "noframes",
    "ol",
    "optgroup",
    "option",
    "p",
    "param",
    "search",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "title",
    "tr",
    "track",
    "ul",
];

#[cfg(test)]
pub mod tests {
    use markdown::mdast::Node;

    use super::*;

    /// As the kit has it.
    pub fn parse(text: &str) -> Option<Node> {
        let parse = || {
            let mut options = markdown::ParseOptions::gfm();
            options.constructs.math_text = true;
            options.constructs.math_flow = true;
            markdown::to_mdast(text, &options).unwrap()
        };
        // It panics on some texts, which the kit then shows as they are.
        std::panic::catch_unwind(parse).ok()
    }

    /// The nodes in the tree.
    pub fn nodes(root: &Node) -> Vec<&Node> {
        let mut nodes = vec![root];
        let mut next = 0;
        while let Some(node) = nodes.get(next).copied() {
            nodes.extend(node.children().into_iter().flatten());
            next += 1;
        }
        nodes
    }

    /// Lines of all that matters here, in every order: the numbers say which.
    pub struct Random(pub u64);

    impl Random {
        fn next(&mut self, below: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as usize % below
        }

        pub fn text(&mut self) -> String {
            const PARTS: [&str; 60] = [
                " ",
                " ",
                "  ",
                "   ",
                "    ",
                "     ",
                "\t",
                "\t",
                "> ",
                ">",
                "> > ",
                "- ",
                "- ",
                "-",
                "* ",
                "*",
                "+ ",
                "1. ",
                "1. ",
                "2. ",
                "10) ",
                "1.",
                "[^a]: ",
                "[^b]:",
                "a",
                "b c",
                "#4",
                "# ",
                "#",
                "@a.ts:3",
                "```",
                "```",
                "```ts",
                "````",
                "~~~",
                "~~~~ a",
                "$$",
                "`",
                "***",
                "---",
                "===",
                "=",
                "<div>",
                "</div>",
                "<x>",
                "<x a=\"b\" c>",
                "<x",
                "<!-- ",
                "-->",
                "<pre>",
                "</pre>",
                "<?",
                "?>",
                "| a | b |",
                "|---|---|",
                "|",
                "[a]: /b",
                "[a]: ",
                "\\",
                "**b** <br>",
            ];
            let mut text = String::new();
            for _ in 0..1 + self.next(9) {
                for _ in 0..self.next(5) {
                    text.push_str(PARTS[self.next(PARTS.len())]);
                }
                text.push('\n');
            }
            text
        }

        /// Lines with many quotes and lists in each other.
        pub fn nested(&mut self) -> String {
            const PARTS: [&str; 16] = [
                "> ", ">", "- ", "- ", "* ", "+ ", "-  ", "-\t", "1. ", "2) ", "1.", "[^a]: ", "  ", "a",
                "- - - ", ">>>>",
            ];
            let mut text = String::new();
            for _ in 0..1 + self.next(4) {
                text.push_str(&"  ".repeat(self.next(30)));
                let one = self.next(PARTS.len());
                for _ in 0..self.next(40) {
                    let part = if self.next(4) > 0 { one } else { self.next(PARTS.len()) };
                    text.push_str(PARTS[part]);
                }
                text.push_str(["\n", "a\n", "```\n", "\n\n", "\r\n"][self.next(5)]);
            }
            text
        }
    }

    /// How many texts to try: more to look for what is rare.
    pub fn rounds() -> usize {
        std::env::var("ROUNDS").ok().and_then(|rounds| rounds.parse().ok()).unwrap_or(20_000)
    }

    /// The lines of code and of HTML, as the parser has them, without the blank ones.
    fn literal(text: &str) -> Option<Vec<usize>> {
        let root = parse(text)?;
        let lines: Vec<&str> = text.split('\n').collect();
        let mut literal = Vec::new();
        for node in nodes(&root) {
            // HTML within text has a paragraph around it.
            let is_block = matches!(node, Node::Code(_) | Node::Math(_) | Node::Html(_));
            if is_block && !within_text(&root, node) {
                let place = node.position().unwrap();
                // What a container ends has its end at the start of the next line.
                literal.extend(place.start.line - 1..place.end.line - usize::from(place.end.column == 1));
            }
        }
        literal.retain(|line| {
            lines.get(*line).is_some_and(|line| !line.trim_matches([' ', '\t', '>']).is_empty())
        });
        literal.sort();
        literal.dedup();
        Some(literal)
    }

    /// Whether it is a part of a paragraph, a heading or a cell.
    pub fn within_text(root: &Node, node: &Node) -> bool {
        nodes(root).into_iter().any(|parent| {
            matches!(
                parent,
                Node::Paragraph(_)
                    | Node::Heading(_)
                    | Node::TableCell(_)
                    | Node::Emphasis(_)
                    | Node::Strong(_)
                    | Node::Delete(_)
                    | Node::Link(_)
                    | Node::LinkReference(_)
            ) && parent
                .children()
                .is_some_and(|children| children.iter().any(|child| std::ptr::eq(child, node)))
        })
    }

    /// The lines that the parser takes for code or HTML, and those that `Blocks` does. None when the parser
    /// fails.
    fn compare(text: &str) -> Option<[Vec<usize>; 2]> {
        let mut blocks = Blocks::default();
        let mut found = Vec::new();
        for (ix, line) in text.split('\n').enumerate() {
            let is_empty = line.trim_matches([' ', '\t', '>']).is_empty();
            if blocks.read(line, 0).kind == Kind::Literal && !is_empty {
                found.push(ix);
            }
        }
        Some([literal(text)?, found])
    }

    /// The shortest text that is like `text` and still `fails`.
    pub fn shortest(text: &str, fails: impl Fn(&str) -> bool) -> String {
        let mut text = text.to_owned();
        'shorter: loop {
            for length in [8, 4, 2, 1] {
                for (at, _) in text.char_indices() {
                    let Some(end) = text
                        .char_indices()
                        .map(|(at, _)| at)
                        .chain([text.len()])
                        .find(|end| *end >= at + length)
                    else {
                        continue;
                    };
                    let shorter = format!("{}{}", &text[..at], &text[end..]);
                    if fails(&shorter) {
                        text = shorter;
                        continue 'shorter;
                    }
                }
            }
            return text;
        }
    }

    #[test]
    fn lines_are_what_the_parser_takes_them_for() {
        let mut random = Random(0x9E37_79B9_7F4A_7C15);
        let differs = |text: &str| compare(text).is_some_and(|[expected, found]| expected != found);
        let mut wrong: Vec<String> =
            (0..rounds()).map(|_| random.text()).filter(|text| differs(text)).collect();
        println!("WRONG {}", wrong.len());
        wrong.truncate(60);
        let mut wrong: Vec<String> = wrong.iter().map(|text| shortest(text, differs)).collect();
        wrong.sort();
        wrong.dedup();
        for text in &wrong {
            println!("{text:?} {:?}", compare(text).unwrap());
        }
        assert!(wrong.is_empty());
    }
}
