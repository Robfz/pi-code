//! What `TextView` doesn't draw as the web client does: references as chips, and images behind a click.

use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash, Hasher};

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use gpui_kit::assets::IconName;
use gpui_kit::base::text::markdown_ast::Node;
use gpui_kit::component::text::{
    InlineElement, InlineRenderContext, MarkdownExtensions, MarkdownNode, MarkdownParseContext,
    MarkdownPlugin,
};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex};
use gpui_kit::*;
use pi_code_client::refs::{Ref, find_refs, pr_of_url};

use super::References;
use super::nesting::TooDeep;
use super::source::REF_QUOTE;
use crate::store::Store;
use crate::views::images::{Origin, image_in_text};
use crate::views::look::Look;
use crate::views::ref_text;
use crate::visible::visible;
use crate::web_url::WebUrl;

/// A link with more text than this stays one: a chip doesn't wrap.
const MAX_LABEL: usize = 48;

/// The extensions of a text's parser. Another `parse` makes it parse the text again.
pub fn extensions(references: &References, parse: u64) -> MarkdownExtensions {
    thread_local! {
        /// The last ones used: texts differ by little else than whether they have references.
        static LAST: RefCell<Vec<(References, u64, MarkdownExtensions)>> = const { RefCell::new(Vec::new()) };
    }
    LAST.with_borrow_mut(|last| {
        if let Some((.., extensions)) = last.iter().find(|(of, at, _)| of == references && *at == parse) {
            return extensions.clone();
        }
        let mut hasher = DefaultHasher::new();
        (references, parse).hash(&mut hasher);
        let extensions = MarkdownExtensions::default().plugin(TooDeep).plugin(InlineImage).plugin(BlockImage);
        let extensions = match references {
            References::Plain => extensions,
            References::Chips { store, repo } => {
                extensions.plugin(Chips { store: store.clone(), repo: repo.clone() })
            }
        };
        let extensions = extensions.parser_revision(hasher.finish());
        last.insert(0, (references.clone(), parse, extensions.clone()));
        last.truncate(4);
        extensions
    })
}

/// References to lines and pull requests.
struct Chips {
    store: WeakEntity<Store>,
    repo: Option<SharedString>,
}

struct Chip {
    label: SharedString,
    reference: Ref,
    /// Of a pull request, on GitHub.
    url: Option<(u32, SharedString)>,
    /// Whether the text has it as code.
    is_code: bool,
}

impl Chips {
    fn url(&self, number: u32) -> Option<(u32, SharedString)> {
        let repo = self.repo.as_ref()?;
        Some((number, format!("https://github.com/{repo}/pull/{number}").into()))
    }
}

impl MarkdownPlugin for Chips {
    fn name(&self) -> &str {
        "reference"
    }

    fn parse(&self, node: &Node, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let (chip, text) = match node {
            Node::InlineCode(code) => {
                let mut refs = find_refs(&code.value);
                let (range, reference) = refs.pop().filter(|_| refs.is_empty())?;
                if range != (0..code.value.len()) {
                    return None;
                }
                let url = match reference {
                    Ref::Pr(number) => self.url(number),
                    Ref::Lines(_) => None,
                };
                let is_code = !cx.node_source(node)?.starts_with(REF_QUOTE);
                (Chip { label: visible(code.value.clone()), reference, url, is_code }, code.value.clone())
            }
            Node::Link(link) => {
                let number = pr_of_url(&link.url, self.repo.as_ref()?)?;
                let text: String = link.children.iter().map(Node::to_string).collect();
                let is_bare = text.trim_end_matches('/') == link.url.trim_end_matches('/');
                // It opens what the link leads to, whatever else its text names.
                let names_another = find_refs(&text).iter().any(|(_, named)| *named != Ref::Pr(number));
                let label = if is_bare || names_another { format!("#{number}") } else { text.clone() };
                if label.len() > MAX_LABEL {
                    return None;
                }
                let (reference, url) = (Ref::Pr(number), self.url(number));
                (Chip { label: visible(label), reference, url, is_code: false }, text)
            }
            _ => return None,
        };
        Some(MarkdownNode::new(self.name().to_owned(), chip).text(text + line_break(node, cx)))
    }

    fn render_inline(
        &self,
        node: &MarkdownNode,
        context: &InlineRenderContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<InlineElement> {
        let Chip { label, reference, url, is_code } = node.data()?;
        let look = Look::of(cx);
        let size = context.font_size() * 0.875;
        let line = (size * 1.4).ceil();
        let run = TextRun {
            len: label.len(),
            font: font(cx.theme().mono_font_family.clone()),
            color: look.link,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let text = window.text_system().shape_line(label.clone(), size, &[run], None);
        let baseline = (line - text.ascent - text.descent) / 2. + text.ascent;
        let chip = |id: &'static str| {
            let (ground, radius) =
                if *is_code { (look.chip, px(8.)) } else { (look.link.opacity(0.12), px(5.)) };
            let chip = div().id(id).test_support().role(Role::Link).h(line).rounded(radius).bg(ground);
            let chip = chip.font_family(look.mono_font.clone()).text_size(size).line_height(line);
            chip.text_color(look.link).cursor_pointer().hover(|chip| chip.bg(look.link.opacity(0.2)))
        };
        // The label can be any words, and lose its start.
        let opens = match reference {
            Ref::Pr(number) => format!("Open #{number}").into(),
            Ref::Lines(_) => label.clone(),
        };
        let (store, reference) = (self.store.clone(), reference.clone());
        let reference = chip("reference")
            .aria_label(label.clone())
            .on_click(move |_, window, cx| {
                if ref_text::open(&store, &reference, window, cx) {
                    // The press gives the focus to the text, in a deferred call too. When nothing has it,
                    // the composer gets it back.
                    window.defer(cx, |window, cx| window.blur(cx));
                }
            })
            .px(size * 0.38)
            .max_w(crate::views::column_width(window, cx))
            .truncate()
            .text_ellipsis_start()
            .child(label.clone())
            .tooltip(move |window, cx| Tooltip::new(opens.clone()).build(window, cx));
        let link = url.clone().map(|(number, url)| {
            let label = SharedString::from(format!("Open #{number} on GitHub"));
            chip("open-pr")
                .aria_label(label.clone())
                .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
                .flex()
                .items_center()
                .px(size * 0.3)
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    cx.open_url(&url);
                })
                .child(Icon::new(IconName::ExternalLink).size(size * 0.9))
        });
        let element = match link {
            None => reference.into_any_element(),
            Some(link) => h_flex().gap(size * 0.2).child(reference).child(link).into_any_element(),
        };
        Some(InlineElement::new(element).with_baseline(baseline))
    }
}

/// The line break after a node, which is a part of its text: the kit leaves out of a selection the one
/// that the text after an element of ours starts with.
fn line_break(node: &Node, cx: &MarkdownParseContext<'_>) -> &'static str {
    let after = node.position().and_then(|position| cx.source().get(position.end.offset..));
    let after = after.unwrap_or_default().trim_start_matches(['*', '_', '~']);
    let is_break = after.trim_start_matches([' ', '\\', '\r']).starts_with('\n');
    if is_break && !after.starts_with('\n') { "\n" } else { "" }
}

/// Images between words, and those that are HTML.
struct InlineImage;

/// An image that is a block of HTML.
struct BlockImage;

struct Image {
    alt: SharedString,
    origin: Origin,
}

fn parse_image(name: &str, node: &Node) -> Option<MarkdownNode> {
    let (url, alt) = match node {
        Node::Image(image) => (image.url.clone(), image.alt.clone()),
        Node::Html(html) => {
            let tag = html.value.trim().strip_prefix("<img")?.strip_suffix('>')?;
            if !tag.starts_with([' ', '\n', '\t', '/']) || tag.contains('<') {
                return None;
            }
            (attribute(tag, "src").unwrap_or_default(), attribute(tag, "alt").unwrap_or_default())
        }
        _ => return None,
    };
    let origin = origin(&url);
    let node_with = |origin| MarkdownNode::new(name.to_owned(), Image { alt: alt.clone().into(), origin });
    Some(match origin {
        // Its text is the file.
        Origin::Data(_) => node_with(origin).text(alt.clone()).markdown(alt.clone()),
        _ => node_with(origin),
    })
}

/// The value of an HTML tag's attribute.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let mut rest = tag;
    loop {
        let at = rest.find(name)?;
        let (before, after) = (&rest[..at], &rest[at + name.len()..]);
        rest = after;
        let Some(value) = after.trim_start().strip_prefix('=').map(str::trim_start) else { continue };
        if !before.ends_with([' ', '\n', '\t', '"', '\'']) {
            continue;
        }
        let quoted = value.strip_prefix(['"', '\'']);
        let end = match quoted {
            Some(quoted) => quoted.find(&value[..1])?,
            None => value.find(char::is_whitespace).unwrap_or(value.len()),
        };
        return Some(quoted.unwrap_or(value)[..end].replace("&amp;", "&"));
    }
}

/// What may be done to show the image at `url`.
fn origin(url: &str) -> Origin {
    let url = url.trim();
    let is_scheme =
        |scheme: &str| url.get(..scheme.len()).is_some_and(|start| start.eq_ignore_ascii_case(scheme));
    if is_scheme("data:image/") {
        let data = url.split_once(',').filter(|(kind, _)| kind.ends_with(";base64"));
        let bytes = data.and_then(|(_, data)| BASE64_STANDARD.decode(data).ok());
        return bytes.map_or(Origin::Blocked, |bytes| Origin::Data(bytes.into()));
    }
    match WebUrl::parse(url).filter(WebUrl::is_secure) {
        Some(WebUrl { url, host }) => Origin::Remote { url, host },
        None => Origin::Blocked,
    }
}

impl MarkdownPlugin for InlineImage {
    fn name(&self) -> &str {
        "image"
    }

    fn parse(&self, node: &Node, _: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        #[cfg(test)]
        crate::views::renders::count(&crate::views::renders::PARSED);
        parse_image(self.name(), node)
    }

    fn render(&self, node: &MarkdownNode, window: &mut Window, cx: &mut App) -> impl IntoElement {
        div().children(node.data::<Image>().map(|image| image_in_text(&image.alt, &image.origin, window, cx)))
    }
}

impl MarkdownPlugin for BlockImage {
    fn is_block(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        "image-block"
    }

    fn parse(&self, node: &Node, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let image = parse_image(self.name(), node)?;
        // A block's node isn't given its source.
        let source = cx.node_source(node).unwrap_or_default().to_owned();
        Some(if image.as_text().is_empty() { image.text(source) } else { image })
    }

    fn render(&self, node: &MarkdownNode, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let image = node.data::<Image>().map(|image| image_in_text(&image.alt, &image.origin, window, cx));
        div().flex().children(image)
    }
}

#[cfg(test)]
mod tests {
    use super::{Origin, attribute, origin};

    #[test]
    fn an_image_is_shown_loaded_on_a_click_or_never() {
        let remote = |url: &str, host: &str| Origin::Remote {
            url: url.to_owned().into(),
            host: host.to_owned().into(),
        };
        assert_eq!(origin("https://x.example/a.png"), remote("https://x.example/a.png", "x.example"));
        assert_eq!(origin(" HTTPS://X.example?b"), remote("https://x.example/?b", "x.example"));
        assert_eq!(origin("data:image/png;base64,AQID"), Origin::Data([1, 2, 3].into()));
        for url in [
            "http://x.example/a.png",
            "javascript:alert(1)",
            "data:text/html,<b>x</b>",
            "file:///etc/hosts",
            "relative/a.png",
            "https://",
            "https://a.example@x.example/a.png",
            "https://x.example\\@a.example/a.png",
            "",
        ] {
            assert_eq!(origin(url), Origin::Blocked, "{url}");
        }
    }

    #[test]
    fn reads_the_attributes_of_a_tag() {
        let tag = " data-src=\"no\" src = 'https://x.example/?a=1&amp;b=2' alt=\"An image\" width=3";
        assert_eq!(attribute(tag, "src").as_deref(), Some("https://x.example/?a=1&b=2"));
        assert_eq!(attribute(tag, "alt").as_deref(), Some("An image"));
        assert_eq!(attribute(tag, "width").as_deref(), Some("3"));
        assert_eq!(attribute(tag, "height"), None);
    }
}
