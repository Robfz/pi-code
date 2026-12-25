//! What leads out of the transcript to the browser. The URLs come from tools, from extensions and from
//! the pages they read.

use std::collections::HashSet;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::v_flex;
use gpui_kit::*;
use serde_json::Value;

use crate::tools::Body;
use crate::views::lines::Lines;
use crate::views::look::{Look, MICRO};
use crate::views::selectable;
use crate::visible::visible;
use crate::web_url::WebUrl;

/// `text` as a link to `url`. Only as text when that isn't a web page.
pub fn link(id: SharedString, url: &str, text: &SharedString, cx: &App) -> AnyElement {
    let Some(WebUrl { url, .. }) = WebUrl::parse(url) else {
        // As it is when it is copied, with what doesn't show in it told.
        return div().w_full().child(Rc::new(Lines::plain(text.clone())).view(id, None)).into_any_element();
    };
    let shown = visible(text.clone());
    div()
        .id(id)
        .role(Role::Link)
        .aria_label(shown.clone())
        .test_support()
        .max_w_full()
        .text_color(Look::of(cx).link)
        .cursor_pointer()
        .hover(|link| link.underline())
        .on_click(move |_, _, cx| cx.open_url(&url))
        .child(shown)
        .into_any_element()
}

/// Leads to the page where the user picks the sources of a search, which waits for it.
pub fn review(id: SharedString, url: &SharedString, cx: &App) -> Div {
    let Some(WebUrl { url, .. }) = WebUrl::parse(url) else {
        let text = SharedString::from(format!("Curator: {}", visible(url.clone())));
        return div().text_size(MICRO).text_color(Look::of(cx).muted).child(selectable(&id, &text));
    };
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

/// The sources, a line each: the title as a link, and the host. `name` tells the list from others in the
/// body. None without any.
pub fn source_list(name: &str, sources: &[Source], body: &Body, cx: &App) -> Option<Div> {
    let look = Look::of(cx);
    let lines = sources.iter().enumerate().map(|(ix, Source { title, url })| {
        let text = if title.is_empty() { url } else { title };
        let link = link(body.id(&format!("{name}-{ix}")), url, text, cx);
        // Without a host that would be opened, all of it.
        let host = WebUrl::parse(url).map_or_else(|| visible(url.clone()), |url| url.host);
        let host = div().text_color(look.muted).child(format!("· {host}"));
        div().flex().flex_wrap().gap_x_1().child(link).child(host)
    });
    (!sources.is_empty()).then(|| v_flex().gap_1().children(lines))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Source, listed_sources, sources_in_text};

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
}
