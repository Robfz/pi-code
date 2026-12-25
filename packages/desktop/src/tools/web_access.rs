//! The web tools: `web_search`, `source_check`, `fetch_content` and `get_search_content`.

use gpui_kit::assets::IconName;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::Button;
use gpui_kit::*;
use serde_json::Value;

use super::{Target, ToolCall, ToolLabel, ToolRenderer, plural, strings, truncate};

const MAX_TARGET: usize = 120;

fn text(text: &str) -> Option<Target> {
    Some(Target::Text(truncate(text, MAX_TARGET)))
}

/// A string in the details of a call that is done.
fn detail<'a>(call: &'a ToolCall, key: &str) -> Option<&'a str> {
    call.result.as_ref().filter(|_| !call.has_failed())?;
    call.details()?.get(key)?.as_str()
}

/// "· 3 sources", as the details count them.
fn source_count(call: &ToolCall, key: &str) -> Option<String> {
    call.result.as_ref().filter(|_| !call.has_failed())?;
    let count = call.details()?.get(key).and_then(Value::as_u64)?;
    Some(format!("· {}", plural(count as usize, "source", "sources")))
}

pub struct WebSearch;

impl ToolRenderer for WebSearch {
    fn label(&self, call: &ToolCall) -> ToolLabel {
        let mut queries = strings(&call.args, "queries");
        if queries.is_empty() {
            queries.extend(call.arg("query").filter(|query| !query.is_empty()));
        }
        let target = match queries[..] {
            [] => None,
            [query] => Some(Target::Text(format!("\"{}\"", truncate(query, MAX_TARGET)))),
            _ => Some(Target::Text(format!("{} queries", queries.len()))),
        };
        ToolLabel::new(IconName::Globe, call.verb("Searching web", "Searched web", "Web search failed"))
            .target(target)
            .meta(source_count(call, "totalResults"))
    }
}

pub struct SourceCheck;

impl ToolRenderer for SourceCheck {
    fn label(&self, call: &ToolCall) -> ToolLabel {
        ToolLabel::new(IconName::Globe, call.verb("Checking", "Checked", "Check failed"))
            .target(call.arg("claim").and_then(text))
            .meta(source_count(call, "sourceCount"))
    }
}

pub struct FetchContent;

impl ToolRenderer for FetchContent {
    fn label(&self, call: &ToolCall) -> ToolLabel {
        let urls = strings(&call.args, "urls");
        let target = match urls.len() {
            2.. => Some(Target::Text(format!("{} URLs", urls.len()))),
            _ => {
                let url = urls.first().copied().or_else(|| call.arg("url"));
                detail(call, "title").or(url).and_then(text)
            }
        };
        ToolLabel::new(IconName::Link, call.verb("Fetching", "Fetched", "Fetch failed")).target(target)
    }
}

pub struct GetSearchContent;

impl ToolRenderer for GetSearchContent {
    fn label(&self, call: &ToolCall) -> ToolLabel {
        let found = detail(call, "title").or_else(|| detail(call, "url")).or_else(|| call.arg("url"));
        let number = |key: &str| call.args.get(key).and_then(Value::as_u64);
        let asked = || {
            let query = call.arg("query").map(|query| format!("\"{query}\""));
            let url = || number("urlIndex").map(|ix| format!("URL #{ix}"));
            query.or_else(url).or_else(|| number("queryIndex").map(|ix| format!("query #{ix}")))
        };
        let target = found.map(str::to_owned).or_else(asked);
        ToolLabel::new(IconName::Globe, call.verb("Getting content", "Got content", "Get content failed"))
            .target(target.and_then(|target| text(&target)))
    }
}

/// Opens the page where the user picks the sources of a search that waits for it. Only a web page:
/// the URL comes from an extension.
pub fn review_button(id: SharedString, url: &SharedString) -> Option<impl IntoElement + use<>> {
    let url = url.clone();
    let is_web = ["https://", "http://"].iter().any(|scheme| url.starts_with(scheme));
    is_web.then(|| {
        Button::new(id)
            .outline()
            .small()
            .icon(IconName::ExternalLink)
            .label("Review in curator")
            .on_click(move |_, _, cx| cx.open_url(&url))
    })
}

#[cfg(test)]
mod tests {
    use pi_code_client::turns::CallStatus::{Done, Running};
    use serde_json::json;

    use super::super::testing::{call, line, with_result};

    #[test]
    fn the_line_says_what_is_looked_for_and_what_was_found() {
        for (name, args, status, expected) in [
            ("web_search", json!({ "query": "gpui" }), Running, "Searching web \"gpui\""),
            ("web_search", json!({ "queries": ["a", "b"] }), Done, "Searched web 2 queries"),
            ("source_check", json!({ "claim": "x" }), Done, "Checked x"),
            ("fetch_content", json!({ "url": "https://a.example" }), Done, "Fetched https://a.example"),
            ("fetch_content", json!({ "urls": ["a", "b"] }), Running, "Fetching 2 URLs"),
            ("get_search_content", json!({ "queryIndex": 1 }), Done, "Got content query #1"),
        ] {
            assert_eq!(line(&call(name, args, status)), expected);
        }
        let search = call("web_search", json!({ "query": "gpui" }), Done);
        let search = with_result(search, "", json!({ "totalResults": 1 }));
        assert_eq!(line(&search), "Searched web \"gpui\" · 1 source");
        let fetch = call("fetch_content", json!({ "url": "https://a.example" }), Done);
        assert_eq!(line(&with_result(fetch, "", json!({ "title": "A page" }))), "Fetched A page");
    }
}
