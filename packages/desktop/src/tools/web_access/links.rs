//! What leads out of the transcript to the browser. The URLs come from tools, from extensions and from
//! the pages they read.

use std::collections::HashSet;

use gpui_kit::assets::IconName;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::v_flex;
use gpui_kit::*;
use serde_json::Value;

use crate::tools::Body;
use crate::views::look::{Look, MICRO};
use crate::views::selectable;

/// Whether the browser may be asked to open it. Another scheme can open a file or start an app.
pub fn is_web_url(url: &str) -> bool {
    let has = |scheme: &str| url.get(..scheme.len()).is_some_and(|start| start.eq_ignore_ascii_case(scheme));
    has("https://") || has("http://")
}

/// `text` as a link to `url`. Only as text when that isn't a web page.
pub fn link(id: SharedString, url: &SharedString, text: SharedString, cx: &App) -> AnyElement {
    if !is_web_url(url) {
        return selectable(&id, &text).max_w_full().into_any_element();
    }
    let url = url.clone();
    div()
        .id(id)
        .role(Role::Link)
        .aria_label(text.clone())
        .test_support()
        .max_w_full()
        .text_color(Look::of(cx).link)
        .cursor_pointer()
        .hover(|link| link.underline())
        .on_click(move |_, _, cx| cx.open_url(&url))
        .child(text)
        .into_any_element()
}

/// Leads to the page where the user picks the sources of a search, which waits for it.
pub fn review(id: SharedString, url: &SharedString, cx: &App) -> Div {
    if !is_web_url(url) {
        let text = SharedString::from(format!("Curator: {url}"));
        return div().text_size(MICRO).text_color(Look::of(cx).muted).child(selectable(&id, &text));
    }
    let url = url.clone();
    let button = Button::new(id)
        .outline()
        .small()
        .icon(IconName::ExternalLink)
        .label("Review in curator")
        .on_click(move |_, _, cx| cx.open_url(&url));
    div().flex().child(button)
}

/// A page that an answer goes by.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    title: SharedString,
    url: SharedString,
}

impl Source {
    fn new(title: &str, url: &str) -> Self {
        Self { title: title.trim().to_owned().into(), url: url.to_owned().into() }
    }
}

/// The sources that a result's details list under `sources`.
pub fn listed_sources(value: &Value) -> Vec<Source> {
    let text = |source: &Value, key: &str| source[key].as_str().unwrap_or_default().to_owned();
    let sources = value["sources"].as_array().into_iter().flatten();
    let sources = sources.map(|source| Source::new(&text(source, "title"), &text(source, "url")));
    sources.filter(|source| !source.url.is_empty()).collect()
}

/// The sources named in a search's text, on lines like `Source: Title (https://…)`.
pub fn sources_in_text(text: &str) -> Vec<Source> {
    let mut seen = HashSet::new();
    let sources = text.lines().filter_map(source_line);
    sources.filter(|(_, url)| seen.insert(*url)).map(|(title, url)| Source::new(title, url)).collect()
}

fn source_line(line: &str) -> Option<(&str, &str)> {
    let (title, url) = line.strip_prefix("Source: ")?.trim_end().strip_suffix(')')?.rsplit_once(" (")?;
    let address = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    // It can have parentheses of its own, one pair, and not at its start.
    let parens: String = address.chars().filter(|c| "()".contains(*c)).collect();
    let is_url = !address.is_empty()
        && !address.starts_with('(')
        && !address.contains(char::is_whitespace)
        && ["", "()"].contains(&&*parens);
    (is_url && !title.is_empty()).then_some((title, url))
}

/// The host of a URL, with its port unless that is the scheme's own.
fn host(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else { return url.to_owned() };
    let authority = rest.split(['/', '\\', '?', '#']).next().unwrap_or_default();
    // What is before an `@` can look like another host.
    let host = authority.rsplit('@').next().unwrap_or_default().to_ascii_lowercase();
    let port = if scheme.eq_ignore_ascii_case("https") { ":443" } else { ":80" };
    host.strip_suffix(port).map(str::to_owned).unwrap_or(host)
}

/// The sources, a line each: the title as a link, and the host. `name` tells the list from others in the
/// body. None without any.
pub fn source_list(name: &str, sources: &[Source], body: &Body, cx: &App) -> Option<Div> {
    let look = Look::of(cx);
    let lines = sources.iter().enumerate().map(|(ix, Source { title, url })| {
        let text = if title.is_empty() { url } else { title };
        let link = link(body.id(&format!("{name}-{ix}")), url, text.clone(), cx);
        let host = div().text_color(look.muted).child(format!("· {}", host(url)));
        div().flex().flex_wrap().gap_x_1().child(link).child(host)
    });
    (!sources.is_empty()).then(|| v_flex().gap_1().children(lines))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Source, host, is_web_url, listed_sources, sources_in_text};

    #[test]
    fn only_web_pages_are_opened() {
        for url in ["https://a.example", "http://a.example", "HTTPS://A.EXAMPLE"] {
            assert!(is_web_url(url), "{url}");
        }
        for url in ["", "http:", "file:///etc/hosts", "javascript:alert(1)", " https://a.example", "/a", "é"]
        {
            assert!(!is_web_url(url), "{url}");
        }
    }

    #[test]
    fn sources_are_read_from_a_search_text() {
        let text = "a\nSource: T (https://x.example/a_(b))\nSource: T (https://x.example/a_(b))\r\n\
            Source: Notes (2024) (http://y.example) \nSource: (https://z.example)\n\
            Source: Mail (mailto:a@b.example)\nSource: Two (https://a.example b)\n see Source: U (https://u.example)";
        let expected =
            [Source::new("T", "https://x.example/a_(b)"), Source::new("Notes (2024)", "http://y.example")];
        assert_eq!(sources_in_text(text), expected);
    }

    #[test]
    fn sources_without_a_url_are_left_out() {
        let sources =
            json!({ "sources": [{ "title": "A", "url": "https://a.example" }, { "title": "B" }, 1] });
        assert_eq!(listed_sources(&sources), [Source::new("A", "https://a.example")]);
        assert_eq!(listed_sources(&json!(null)), []);
    }

    #[test]
    fn the_host_is_the_one_that_is_opened() {
        for (url, expected) in [
            ("https://Docs.Example/a?b=https://c.example", "docs.example"),
            ("https://a.example:443/", "a.example"),
            ("http://a.example:8080#b", "a.example:8080"),
            ("https://bank.example@b.example/", "b.example"),
            ("https://b.example\\@bank.example", "b.example"),
            ("not a url", "not a url"),
        ] {
            assert_eq!(host(url), expected);
        }
    }
}
