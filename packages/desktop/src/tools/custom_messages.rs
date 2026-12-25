//! The messages extensions add to the transcript, by their type. Those of the web and MCP extensions
//! have cards of their own; another shows its type and its text as Markdown.

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::protocol::CustomMessage;
use serde_json::Value;

use super::parts::{markdown_box, section};
use super::web_access::MAX_RESULTS;
use super::{Body, NamedText};
use crate::views::look::{BODY, BODY_LINE, ICON, LEAD_GAP, Look, MICRO, MICRO_LINE, SMALL_ICON};
use crate::views::{body_card, selectable};

const CONTENT: &str = "content";
const RESULTS: &str = "results";
/// The sections with the results of a search, and with what the user sent of an interface.
const ALL_RESULTS: &str = "all-results";
const CONTEXT: &str = "context";

/// How the messages of a type show.
enum Kind {
    /// The text on a line with an icon.
    Line(IconName),
    /// Search results behind a title.
    Results,
    /// What the user did in the interface of an MCP server.
    UiPrompt,
    UiIntent,
    UiContext,
    Other,
}

fn kind(custom_type: &str) -> Kind {
    match custom_type {
        "web-search-content-ready" => Kind::Line(IconName::Globe),
        "web-search-error" => Kind::Line(IconName::CircleAlert),
        "web-search-results" => Kind::Results,
        "curator-config" => Kind::Line(IconName::Settings),
        "google-account" => Kind::Line(IconName::User),
        "mcp-oauth-status" => Kind::Line(IconName::KeyRound),
        "mcp-ui-prompt" => Kind::UiPrompt,
        "mcp-ui-intent" => Kind::UiIntent,
        "mcp-ui-context" => Kind::UiContext,
        _ => Kind::Other,
    }
}

/// Whether it says that something failed.
fn is_error(message: &CustomMessage) -> bool {
    match &*message.custom_type {
        "web-search-error" => true,
        "google-account" => message.details["available"] == false,
        "mcp-oauth-status" => message.details["status"] == "failed",
        _ => false,
    }
}

/// "Search results for "gpui" · 4 sources".
fn results_title(details: &Value) -> String {
    let queries = details["queries"].as_array().into_iter().flatten().filter_map(Value::as_str);
    let title = match queries.collect::<Vec<_>>()[..] {
        [] => "Search results".to_owned(),
        [query] => format!("Search results for \"{query}\""),
        ref queries => format!("Search results ({} queries)", queries.len()),
    };
    match details["totalResults"].as_u64() {
        Some(total) => format!("{title} · {total} sources"),
        None => title,
    }
}

/// "select {"id":3}": what was done in an MCP server's interface, else the message's text.
fn intent(message: &CustomMessage) -> SharedString {
    let Some(intent) = message.details["intent"].as_str() else { return trimmed(message) };
    match message.details.get("params") {
        Some(params) => format!("{intent} {params}").into(),
        None => intent.to_owned().into(),
    }
}

/// The server and tool that a message comes from.
fn origin(details: &Value) -> String {
    let names = ["server", "tool"].into_iter().filter_map(|key| details[key].as_str());
    names.filter(|name| !name.is_empty()).map(|name| format!(" · {name}")).collect()
}

fn trimmed(message: &CustomMessage) -> SharedString {
    let text = message.content.text();
    let trimmed = text.trim();
    if trimmed.len() == text.len() { text.into() } else { trimmed.to_owned().into() }
}

/// `trimmed`, copied once.
fn kept(message: &CustomMessage, body: &Body, cx: &App) -> SharedString {
    body.keep_text("trimmed", cx, || trimmed(message))
}

/// The Markdown `card` shows, as `ToolRenderer::markdown` names it.
pub fn markdown(message: &CustomMessage, body: &Body, cx: &App) -> Vec<NamedText> {
    match kind(&message.custom_type) {
        Kind::Other => vec![(CONTENT.into(), message.content.text().into())],
        Kind::Results if body.is_open(ALL_RESULTS, false, cx) => {
            vec![(RESULTS.into(), kept(message, body, cx))]
        }
        _ => Vec::new(),
    }
}

pub fn card(message: &CustomMessage, body: &Body, _: &mut Window, cx: &mut App) -> AnyElement {
    let look = Look::of(cx);
    let is_error = is_error(message);
    let card = body_card(cx)
        .rounded(px(12.))
        .text_size(MICRO)
        .line_height(MICRO_LINE)
        .when(is_error, |card| card.bg(look.error_soft).text_color(look.error_text));
    let title = |icon: IconName, title: AnyElement| {
        let color = if is_error { look.error } else { look.muted };
        let icon = Icon::new(icon).size(SMALL_ICON).text_color(color);
        let icon = h_flex().flex_none().w(ICON).justify_center().child(icon);
        h_flex().gap(LEAD_GAP).child(icon).child(div().min_w_0().child(title))
    };
    let text_title = |icon: IconName, text: SharedString| {
        title(icon, selectable(&body.id("title"), &text).into_any_element())
    };
    let from_mcp = |what: &'static str| {
        let origin = div().min_w_0().text_color(look.muted).child(origin(&message.details));
        title(IconName::Plug, div().flex().whitespace_nowrap().child(what).child(origin).into_any_element())
    };
    let content = match kind(&message.custom_type) {
        Kind::Line(icon) => text_title(icon, trimmed(message)),
        Kind::Results => {
            let results = section(body, ALL_RESULTS, "Show results", false, cx, |cx| {
                markdown_box(RESULTS, kept(message, body, cx), MAX_RESULTS, body, cx)
            });
            let title = text_title(IconName::Search, results_title(&message.details).into());
            v_flex().gap_1().child(title).child(results)
        }
        Kind::UiPrompt => {
            let prompt = message.details["prompt"].as_str().map(|prompt| prompt.to_owned().into());
            let prompt = prompt.unwrap_or_else(|| trimmed(message));
            v_flex().gap_1().child(from_mcp("UI prompt")).child(selectable(&body.id(CONTENT), &prompt))
        }
        Kind::UiIntent => {
            let intent = look.mono(selectable(&body.id(CONTENT), &intent(message)));
            v_flex().gap_1().child(from_mcp("UI intent")).child(intent.text_size(MICRO))
        }
        Kind::UiContext => {
            let context = section(body, CONTEXT, "Show context", false, cx, |cx| {
                selectable(&body.id(CONTENT), &kept(message, body, cx))
            });
            v_flex().gap_1().child(from_mcp("UI context submitted")).child(context)
        }
        Kind::Other => {
            let name = SharedString::from(message.custom_type.clone());
            let name = look.mono(div()).text_size(MICRO).child(name).into_any_element();
            let text = body.markdown(CONTENT, message.content.text().into(), cx);
            let text = div().text_size(BODY).line_height(BODY_LINE).child(text);
            v_flex().gap_1().child(title(IconName::Puzzle, name).text_color(look.muted)).child(text)
        }
    };
    card.child(content).into_any_element()
}

#[cfg(test)]
mod tests {
    use pi_code_client::protocol::CustomMessage;
    use serde_json::{Value, json};

    use super::{intent, is_error, origin, results_title};

    fn message(custom_type: &str, content: &str, details: Value) -> CustomMessage {
        let message =
            json!({ "customType": custom_type, "content": content, "details": details, "display": true });
        serde_json::from_value(message).unwrap()
    }

    #[test]
    fn results_are_titled_by_their_queries() {
        for (details, expected) in [
            (
                json!({ "queries": ["node lts"], "totalResults": 4 }),
                "Search results for \"node lts\" · 4 sources",
            ),
            (json!({ "queries": ["a", "b"] }), "Search results (2 queries)"),
            (json!(null), "Search results"),
        ] {
            let message = message("web-search-results", "", details);
            assert_eq!(results_title(&message.details), expected);
        }
    }

    #[test]
    fn what_was_done_in_an_mcp_interface_is_named() {
        let details =
            json!({ "server": "design", "tool": "open", "intent": "select", "params": { "id": 3 } });
        let with_params = message("mcp-ui-intent", "text", details);
        assert_eq!(&*intent(&with_params), "select {\"id\":3}");
        assert_eq!(origin(&with_params.details), " · design · open");
        let without = message("mcp-ui-intent", " text\n", json!({ "server": "design" }));
        assert_eq!(&*intent(&without), "text");
        assert_eq!(origin(&without.details), " · design");
    }

    #[test]
    fn failures_are_told_from_the_rest() {
        for (custom_type, details, expected) in [
            ("web-search-error", json!(null), true),
            ("web-search-content-ready", json!(null), false),
            ("google-account", json!({ "available": false }), true),
            ("google-account", json!({ "available": true }), false),
            ("google-account", json!(null), false),
            ("mcp-oauth-status", json!({ "status": "failed" }), true),
            ("mcp-oauth-status", json!({ "status": "ok" }), false),
        ] {
            assert_eq!(is_error(&message(custom_type, "", details)), expected, "{custom_type}");
        }
    }
}
