//! What is nested too deep for the kit, shown as it is written.
//!
//! The kit calls itself for each node within another, on threads with 512 KB of stack, and a text can be
//! anyone's: a page of `<b>` in each other would end the app. What a level takes was measured: 2 KB for a
//! node around blocks, 5 KB for emphasis and for an element of HTML. `source.rs` bounds what the parser
//! itself can't take: thousands of levels.

use gpui_kit::base::text::markdown_ast::Node;
use gpui_kit::component::text::{MarkdownNode, MarkdownParseContext, MarkdownPlugin};
use gpui_kit::*;

/// The most levels: half of the stack.
const MAX_DEPTH: usize = 48;

/// Elements that have nothing in them.
const VOID: [&str; 13] =
    ["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr"];
/// Those that end where another starts.
const IN_ROW: [&str; 8] = ["dd", "dt", "li", "option", "p", "td", "th", "tr"];
/// Those whose content is text, whatever it looks like.
const TEXT: [&str; 4] = ["script", "style", "textarea", "title"];

pub struct TooDeep;

impl MarkdownPlugin for TooDeep {
    fn is_block(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        "too-deep"
    }

    fn parse(&self, node: &Node, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let source = || cx.node_source(node).unwrap_or_default().to_owned();
        is_deep(node).then(|| MarkdownNode::new(self.name().to_owned(), ()).text(source()))
    }

    fn render(&self, node: &MarkdownNode, _: &mut Window, _: &mut App) -> impl IntoElement {
        div().child(SharedString::from(node.as_text().to_owned()))
    }
}

/// Whether more than `MAX_DEPTH` levels are in the node.
fn is_deep(node: &Node) -> bool {
    let mut open = vec![(node, 1)];
    while let Some((node, depth)) = open.pop() {
        let within = if let Node::Html(html) = node { html_depth(&html.value) } else { 0 };
        if depth + within > MAX_DEPTH {
            return true;
        }
        // Tags in text are nodes beside each other, of which the kit makes levels.
        let mut tags = Tags::default();
        for child in node.children().into_iter().flatten() {
            if let Node::Html(html) = child {
                tags.read(&html.value);
            }
            open.push((child, depth + 1 + tags.open.len()));
        }
    }
    false
}

/// How many elements of the HTML are in each other, or more: what isn't closed as it should be counts as open.
fn html_depth(html: &str) -> usize {
    let mut tags = Tags::default();
    let mut most = 0;
    for (at, _) in html.match_indices('<') {
        tags.read(&html[at..]);
        most = most.max(tags.open.len());
    }
    most
}

#[derive(Default)]
struct Tags<'a> {
    open: Vec<&'a str>,
    /// What follows may not be tags, though it looks like it: it closes nothing.
    in_text: bool,
}

impl<'a> Tags<'a> {
    /// Takes in what starts with the tag at the start of `html`.
    fn read(&mut self, html: &'a str) {
        let Some(tag) = html.strip_prefix('<') else { return };
        let end = tag.find('>').unwrap_or(tag.len());
        let has_open = |quote: char| tag[..end].matches(quote).count() % 2 == 1;
        self.in_text |= tag.starts_with(['!', '?']) || has_open('"') || has_open('\'');
        let (closes, tag) = tag.strip_prefix('/').map_or((false, tag), |tag| (true, tag));
        let length = tag.bytes().take_while(u8::is_ascii_alphanumeric).count();
        let name = &tag[..length];
        let is_one = |names: &[&str]| names.iter().any(|other| other.eq_ignore_ascii_case(name));
        if !name.starts_with(|c: char| c.is_ascii_alphabetic()) || is_one(&VOID) {
            return;
        }
        let is_last = !self.in_text && self.open.last().is_some_and(|last| last.eq_ignore_ascii_case(name));
        match closes {
            true if is_last => {
                self.open.pop();
            }
            // What closes another than the last can open it again.
            true => self.open.push(""),
            false if is_last && is_one(&IN_ROW) => {}
            false => self.open.push(name),
        }
        self.in_text |= !closes && is_one(&TEXT);
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{AvailableSpace, Point, TestAppContext, WeakEntity};

    use super::super::blocks::tests::parse;
    use super::super::{MarkdownView, References};
    use super::{html_depth, is_deep};

    /// How deep the kit finds the first block of the text.
    fn is_text(markdown: &str) -> bool {
        parse(markdown).unwrap().children().unwrap().iter().any(is_deep)
    }

    #[test]
    fn what_is_nested_as_anyone_would_is_shown() {
        let list =
            |depth: usize| (0..depth).map(|ix| format!("{}- a\n", "  ".repeat(ix))).collect::<String>();
        let table = "| a |\n|---|\n".to_owned() + &"| <sub>**a** *b*</sub><br>c <kbd>d</kbd> |\n".repeat(200);
        let rows = "<tr>\n<td>1</td>\n<td><b>a</b><br><img src=\"x\"></td>\n".repeat(200);
        let html = format!("<table>\n{rows}</table>\n");
        let items = format!("<ul>\n{}</ul>", "<li>a <a href=\"b\">c</a></li>\n".repeat(200));
        for text in [list(10), "> ".repeat(12) + "**a *b***", table, html, items] {
            assert!(!is_text(&text), "{text}");
        }
    }

    #[test]
    fn what_isnt_closed_as_it_should_counts() {
        for (html, depth) in [
            ("<div><b>a</b><b>c</b></div>", 2),
            ("<div><p>a<p>b</div>", 3),
            ("<b><i></b></i>", 4),
            ("<div><!--</div>--><div>", 3),
            ("<div title=\"</div><div>\"><div>", 4),
            ("<div><script></div></script></div>", 5),
            ("a < b <br/> <3", 0),
        ] {
            assert_eq!(html_depth(html), depth, "{html}");
        }
    }

    type Form = (&'static str, fn(usize) -> String);

    /// Everything that can be in itself.
    const FORMS: [Form; 24] = [
        ("quotes", |n| "> ".repeat(n) + "a"),
        ("tight quotes", |n| ">".repeat(n) + "a"),
        ("items", |n| "- ".repeat(n) + "a"),
        ("numbers", |n| "1. ".repeat(n) + "a"),
        ("quotes and items", |n| "> - 1) ".repeat(n / 3) + "a"),
        ("indented items", |n| (0..n.min(300)).map(|ix| format!("{}- a\n", "  ".repeat(ix))).collect()),
        ("footnotes", |n| (0..n).map(|ix| format!("[^{ix}]: ")).collect::<String>() + "a\n\n[^1] [^2]"),
        ("strong", |n| "**a ".repeat(n) + &" b**".repeat(n)),
        ("emphasis", |n| "*a _b ".repeat(n / 2) + &" c_ d*".repeat(n / 2)),
        ("marks", |n| "*".repeat(n) + "a" + &"*".repeat(n)),
        ("struck", |n| "~~a ".repeat(n) + &" b~~".repeat(n)),
        ("emphasis over lines", |n| "**a\n".repeat(n) + &"b**\n".repeat(n)),
        ("brackets", |n| "[".repeat(n) + "a" + &"](b)".repeat(n)),
        ("images", |n| "![".repeat(n) + "a" + &"](b)".repeat(n)),
        ("open brackets", |n| "[".repeat(n)),
        ("tags in text", |n| "x ".to_owned() + &"<b>".repeat(n) + "a" + &"</b>".repeat(n)),
        ("quotations", |n| "x ".to_owned() + &"<q>".repeat(n) + "a" + &"</q>".repeat(n)),
        ("open tags in text", |n| "x ".to_owned() + &"<i>".repeat(n) + "a"),
        ("blocks", |n| "<div>".repeat(n) + "a"),
        ("tags", |n| "<div>".to_owned() + &"<b>".repeat(n) + "a" + &"</b>".repeat(n)),
        ("lists", |n| "<ul>\n<li>\n".repeat(n) + "a"),
        ("tables", |n| "<table><tr><td>".repeat(n) + "a"),
        ("tags closed wrong", |n| "<div>".to_owned() + &"<b><p></b>".repeat(n) + "a"),
        ("emphasis in a formula", |n| "$".to_owned() + &"**a ".repeat(n) + &" b**".repeat(n) + "$"),
    ];

    /// The stack that parsing and dropping the text takes, all at once and as it comes, on a thread with
    /// `size` of it.
    fn stack_of(text: String, pieces: usize, size: usize) -> usize {
        const UNUSED: u64 = 0xA5A5_5A5A_A5A5_5A5A;
        let parse = move || {
            let cx = &mut TestAppContext::single();
            cx.update(crate::app::init);
            let cx = cx.add_empty_window();
            let references = References::Chips { store: WeakEntity::new_invalid(), repo: None };
            let mut view = None;
            cx.draw(Point::default(), AvailableSpace::min_size(), |window, cx| {
                view = Some(MarkdownView::new(&"".into(), true, references, window, cx));
                gpui_kit::div()
            });
            let mut view = view.unwrap();
            let mark = 0u64;
            let top = &raw const mark as usize;
            // Without the pages that guard its end, and what this function itself uses.
            let bottom = top - size + (64 << 10);
            for at in (bottom..top - (8 << 10)).step_by(8) {
                // SAFETY: in this thread's stack, below all that is in use.
                unsafe { (at as *mut u64).write_volatile(UNUSED) };
            }
            for piece in 1..=pieces {
                let end = text.floor_char_boundary(text.len() * piece / pieces);
                cx.update(|_, cx| view.update(&text[..end].to_owned().into(), piece < pieces, cx));
                cx.run_until_parked();
            }
            // SAFETY: as above.
            let is_unused = |at: &usize| unsafe { (*at as *const u64).read_volatile() == UNUSED };
            let used = top - (bottom..top).step_by(8).find(|at| !is_unused(at)).unwrap_or(top);
            drop(view);
            cx.update(|_, _| ());
            used
        };
        std::thread::Builder::new().stack_size(size).spawn(parse).unwrap().join().unwrap()
    }

    #[test]
    #[cfg_attr(debug_assertions, ignore = "the stack that optimised code takes: cargo test --release")]
    fn nothing_nested_takes_more_than_the_stack_of_a_worker() {
        for (name, form) in FORMS {
            for levels in [40, 100, 10_000] {
                for pieces in [1, 7] {
                    let used = stack_of(form(levels), pieces, 512 << 10);
                    assert!(used < 320 << 10, "{levels} levels of {name} take {} KB", used >> 10);
                }
            }
        }
    }
}
