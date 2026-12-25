//! The web tools: `web_search`, `source_check`, `fetch_content` and `get_search_content`.

mod links;

use gpui_kit::assets::IconName;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::Value;

use super::parts::{MAX_IMAGE, failure, markdown_box, note, section};
use super::{Body, NamedText, Target, ToolCall, ToolLabel, ToolRenderer, plural, strings, truncate};
use crate::views::images::images;
use crate::views::look::{Look, MICRO, MICRO_LINE};
use crate::views::{body_card, selectable};
pub use links::{is_web_url, review};
use links::{link, listed_sources, source_list, sources_in_text};

const MAX_TARGET: usize = 120;

/// The names of the Markdown in the bodies.
const SUMMARY: &str = "summary";
const RESULTS: &str = "results";
/// The section with them.
const ALL_RESULTS: &str = "all-results";
const CONTENT: &str = "content";

/// The highest that results and pages are in a body.
pub const MAX_RESULTS: Pixels = px(384.);
const MAX_CONTENT: Pixels = px(512.);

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

/// What a call that is done found: its text and its details. None when it failed, which its details can
/// say too.
fn found(call: &ToolCall) -> Option<(SharedString, &Value)> {
    let text = call.output()?;
    let details = call.details().unwrap_or(&Value::Null);
    let has_error = details["error"].as_str().is_some_and(|error| !error.is_empty());
    (!has_error).then(|| (text.into(), details))
}

/// The text of the body under this name. The details have their own copy of it, which can be long.
fn kept(name: &str, value: &Value, body: &Body, cx: &App) -> Option<SharedString> {
    let text = value.as_str().filter(|text| !text.is_empty())?;
    Some(body.keep_text(&format!("{name}-text"), cx, || text.to_owned().into()))
}

/// The card of a web tool's body, in the size of its texts.
fn card(content: Div, cx: &App) -> AnyElement {
    body_card(cx).text_size(MICRO).line_height(MICRO_LINE).child(content).into_any_element()
}

/// How far a running call is.
fn progress(call: &ToolCall, cx: &App) -> Option<Div> {
    let text = call.partial.as_ref().map(|partial| partial.text()).unwrap_or_default();
    let details = call.details().unwrap_or(&Value::Null);
    let phase = details["phase"].as_str().filter(|phase| !phase.is_empty()).unwrap_or("Working…");
    let text = match details["progress"].as_f64() {
        _ if !text.is_empty() => text.into(),
        Some(progress) => format!("{phase} ({}%)", (progress * 100.).round()).into(),
        None => SharedString::from(phase.to_owned()),
    };
    call.status.is_active().then(|| note(text, cx))
}

fn review_of(call: &ToolCall, body: &Body, cx: &App) -> Option<Div> {
    call.curator_url.as_ref().map(|url| review(body.id("review"), url, cx))
}

/// The whole text of a result under a title that opens it.
fn whole_text(title: &'static str, text: SharedString, body: &Body, cx: &mut App) -> Div {
    section(body, ALL_RESULTS, title, false, cx, |cx| markdown_box(RESULTS, text, MAX_RESULTS, body, cx))
}

fn queries(call: &ToolCall) -> Vec<&str> {
    let mut queries = strings(&call.args, "queries");
    if queries.is_empty() {
        queries.extend(call.arg("query").filter(|query| !query.is_empty()));
    }
    queries
}

/// The queries of a call with several.
fn query_list(call: &ToolCall, body: &Body, cx: &App) -> Option<Div> {
    let queries = queries(call);
    let lines = queries.iter().enumerate().map(|(ix, query)| {
        selectable(&body.id(&format!("query-{ix}")), &SharedString::from(format!("\"{query}\"")))
    });
    (queries.len() > 1).then(|| v_flex().gap_0p5().text_color(Look::of(cx).muted).children(lines))
}

/// A query of a search that says what each found.
struct Answer {
    query: SharedString,
    /// None when there is a summary of all.
    text: Option<SharedString>,
    error: Option<SharedString>,
}

fn answers(details: &Value, has_summary: bool, body: &Body, cx: &App) -> Vec<Answer> {
    let answers = details["curatedQueries"].as_array().into_iter().flatten().enumerate();
    let answers = answers.map(|(ix, answer)| {
        let error = kept(&format!("error-{ix}"), &answer["error"], body, cx);
        let is_shown = !has_summary && error.is_none();
        let text = || kept(&answer_name(ix), &answer["answer"], body, cx);
        Answer {
            query: format!("\"{}\"", answer["query"].as_str().unwrap_or_default()).into(),
            text: is_shown.then(text).flatten(),
            error,
        }
    });
    answers.collect()
}

fn answer_name(ix: usize) -> String {
    format!("answer-{ix}")
}

pub struct WebSearch;

impl ToolRenderer for WebSearch {
    fn label(&self, call: &ToolCall) -> ToolLabel {
        let queries = queries(call);
        let target = match queries[..] {
            [] => None,
            [query] => Some(Target::Text(format!("\"{}\"", truncate(query, MAX_TARGET)))),
            _ => Some(Target::Text(format!("{} queries", queries.len()))),
        };
        ToolLabel::new(IconName::Globe, call.verb("Searching web", "Searched web", "Web search failed"))
            .target(target)
            .meta(source_count(call, "totalResults"))
    }

    fn markdown(&self, call: &ToolCall, body: &Body, cx: &App) -> Vec<NamedText> {
        let Some((text, details)) = found(call) else { return Vec::new() };
        let summary = kept(SUMMARY, &details["summary"]["text"], body, cx);
        let has_summary = summary.is_some();
        let mut texts: Vec<NamedText> = summary.map(|text| (SUMMARY.into(), text)).into_iter().collect();
        let mut has_answers = false;
        for (ix, answer) in answers(details, has_summary, body, cx).into_iter().enumerate() {
            has_answers = true;
            texts.extend(answer.text.map(|text| (answer_name(ix).into(), text)));
        }
        if !has_summary && !has_answers && body.is_open(ALL_RESULTS, false, cx) {
            texts.push((RESULTS.into(), text));
        }
        texts
    }

    fn body(&self, call: &ToolCall, body: &Body, _: &mut Window, cx: &mut App) -> AnyElement {
        let look = Look::of(cx);
        let review = review_of(call, body, cx);
        if call.result.is_none() {
            let parts = v_flex().gap_2().children(query_list(call, body, cx));
            return card(parts.children(progress(call, cx)).children(review), cx);
        }
        let Some((text, details)) = found(call) else {
            return card(v_flex().gap_2().children(review).child(failure(call, body, cx)), cx);
        };
        let parts = v_flex().gap_3().children(review).children(query_list(call, body, cx));
        let summary = kept(SUMMARY, &details["summary"]["text"], body, cx);
        let has_summary = summary.is_some();
        let parts = parts.children(summary.map(|summary| {
            let title = div().font_weight(FontWeight::MEDIUM).text_color(look.muted).child("Summary");
            v_flex().gap_1().child(title).child(body.markdown(SUMMARY, summary, cx))
        }));
        let lists = body.keep("sources", cx, |_| match details["curatedQueries"].as_array() {
            Some(answers) if !answers.is_empty() => answers.iter().map(listed_sources).collect(),
            _ => vec![sources_in_text(&text)],
        });
        let answers = answers(details, has_summary, body, cx);
        let answers: Vec<_> = answers.into_iter().zip(&*lists).enumerate().collect();
        if answers.is_empty() {
            let sources = lists.first().and_then(|sources| source_list("source", sources, body, cx));
            let results = (!has_summary).then(|| whole_text("Full results", text, body, cx));
            return card(parts.children(sources).children(results), cx);
        }
        let answers = answers.into_iter().map(|(ix, (answer, sources))| {
            let error = answer.error.map(|error| {
                div().text_color(look.error_text).child(selectable(&body.id(&format!("error-{ix}")), &error))
            });
            let query = selectable(&body.id(&format!("asked-{ix}")), &answer.query);
            v_flex()
                .gap_1()
                .child(query.font_weight(FontWeight::MEDIUM))
                .children(error)
                .children(answer.text.map(|text| body.markdown(&answer_name(ix), text, cx)))
                .children(source_list(&format!("source-{ix}"), sources, body, cx))
        });
        card(parts.children(answers), cx)
    }
}

pub struct SourceCheck;

impl ToolRenderer for SourceCheck {
    fn label(&self, call: &ToolCall) -> ToolLabel {
        ToolLabel::new(IconName::Globe, call.verb("Checking", "Checked", "Check failed"))
            .target(call.arg("claim").and_then(text))
            .meta(source_count(call, "sourceCount"))
    }

    fn markdown(&self, call: &ToolCall, body: &Body, cx: &App) -> Vec<NamedText> {
        let Some((text, details)) = found(call) else { return Vec::new() };
        let summary = kept(SUMMARY, &details["artifact"]["summary"], body, cx);
        let summary = summary.map(|summary| (SUMMARY.into(), summary));
        let artifact = body.is_open(ALL_RESULTS, false, cx).then(|| (RESULTS.into(), text));
        summary.into_iter().chain(artifact).collect()
    }

    fn body(&self, call: &ToolCall, body: &Body, _: &mut Window, cx: &mut App) -> AnyElement {
        let review = review_of(call, body, cx);
        if call.result.is_none() {
            return card(v_flex().gap_2().children(progress(call, cx)).children(review), cx);
        }
        let Some((text, details)) = found(call) else {
            return card(div().child(failure(call, body, cx)), cx);
        };
        let artifact = &details["artifact"];
        let summary = kept(SUMMARY, &artifact["summary"], body, cx);
        let summary = summary.map(|summary| body.markdown(SUMMARY, summary, cx));
        let sources = body.keep("sources", cx, |_| {
            let listed = listed_sources(artifact);
            if listed.is_empty() { sources_in_text(&text) } else { listed }
        });
        let passages = details["passageCount"].as_u64();
        let passages = passages
            .map(|count| note(format!("{} extracted", plural(count as usize, "passage", "passages")), cx));
        let parts = v_flex().gap_3().children(review).children(summary);
        let parts = parts.children(source_list("source", &sources, body, cx)).children(passages);
        card(parts.child(whole_text("Full artifact", text, body, cx)), cx)
    }
}

fn fetched_urls(call: &ToolCall) -> Vec<&str> {
    let mut urls = strings(&call.args, "urls");
    if urls.is_empty() {
        urls.extend(call.arg("url").filter(|url| !url.is_empty()));
    }
    urls
}

fn content_markdown(call: &ToolCall) -> Vec<NamedText> {
    let text = found(call).map(|(text, _)| text).filter(|text| !text.is_empty());
    text.map(|text| (CONTENT.into(), text)).into_iter().collect()
}

/// The pages' URLs over what they hold: images, among them the frames of a video, and text.
fn content_body(
    call: &ToolCall,
    urls: &[&str],
    body: &Body,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let links = urls.iter().enumerate().map(|(ix, url)| {
        let url = SharedString::from((*url).to_owned());
        div().flex().child(link(body.id(&format!("url-{ix}")), &url, url.clone(), cx))
    });
    let links = (!urls.is_empty()).then(|| v_flex().gap_0p5().children(links));
    let parts = v_flex().gap_2().children(links);
    let Some(result) = &call.result else { return card(parts.children(progress(call, cx)), cx) };
    let Some((text, details)) = found(call) else { return card(parts.child(failure(call, body, cx)), cx) };
    let is_cut = details["truncated"] == true;
    let images = images(body, &result.content, MAX_IMAGE, window, cx);
    let text = (!text.is_empty()).then(|| markdown_box(CONTENT, text, MAX_CONTENT, body, cx));
    let parts = parts.children(images).children(text);
    card(parts.when(is_cut, |parts| parts.child(note("Content truncated", cx))), cx)
}

pub struct FetchContent;

impl ToolRenderer for FetchContent {
    fn label(&self, call: &ToolCall) -> ToolLabel {
        let urls = fetched_urls(call);
        let target = match urls.len() {
            2.. => Some(Target::Text(format!("{} URLs", urls.len()))),
            _ => detail(call, "title").or(urls.first().copied()).and_then(text),
        };
        ToolLabel::new(IconName::Link, call.verb("Fetching", "Fetched", "Fetch failed")).target(target)
    }

    fn markdown(&self, call: &ToolCall, _: &Body, _: &App) -> Vec<NamedText> {
        content_markdown(call)
    }

    fn body(&self, call: &ToolCall, body: &Body, window: &mut Window, cx: &mut App) -> AnyElement {
        content_body(call, &fetched_urls(call), body, window, cx)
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

    fn markdown(&self, call: &ToolCall, _: &Body, _: &App) -> Vec<NamedText> {
        content_markdown(call)
    }

    fn body(&self, call: &ToolCall, body: &Body, window: &mut Window, cx: &mut App) -> AnyElement {
        let url = call.details().and_then(|details| details["url"].as_str()).or_else(|| call.arg("url"));
        let url = url.filter(|url| !url.is_empty());
        content_body(call, url.as_slice(), body, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use pi_code_client::turns::CallStatus::{Done, Failed, Running};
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
            ("get_search_content", json!({ "urlIndex": 0 }), Running, "Getting content URL #0"),
            ("web_search", json!({ "query": "gpui" }), Failed, "Web search failed \"gpui\""),
            ("source_check", json!({ "claim": "x\ny" }), Failed, "Check failed x"),
            ("fetch_content", json!({}), Failed, "Fetch failed"),
        ] {
            assert_eq!(line(&call(name, args, status)), expected);
        }
        let search = call("web_search", json!({ "query": "gpui" }), Done);
        let search = with_result(search, "", json!({ "totalResults": 1 }));
        assert_eq!(line(&search), "Searched web \"gpui\" · 1 source");
        let fetch = call("fetch_content", json!({ "url": "https://a.example" }), Done);
        assert_eq!(line(&with_result(fetch, "", json!({ "title": "A page" }))), "Fetched A page");
        // The error's first line is added to these by the row.
        let failed = call("web_search", json!({ "query": "gpui" }), Failed);
        let failed = with_result(failed, "No provider", json!({ "totalResults": 1 }));
        assert_eq!(line(&failed), "Web search failed \"gpui\"");
    }
}
