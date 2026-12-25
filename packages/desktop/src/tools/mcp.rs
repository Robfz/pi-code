//! The MCP adapter's tools: the `mcp` gateway, and `mcp__<server>`, whose arguments name the tool.

use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::v_flex;
use gpui_kit::*;
use pi_code_client::tool_result::MCP_PREFIX;
use serde_json::Value;

use super::parts::{MAX_IMAGE, note, output, section};
use super::{Body, Target, ToolCall, ToolLabel, ToolRenderer, generic};
use crate::ansi::plain_text;
use crate::views::body_card;
use crate::views::images::images;

pub struct Mcp;

impl ToolRenderer for Mcp {
    fn label(&self, call: &ToolCall) -> ToolLabel {
        let Some((server, action)) = describe(call) else { return generic::Generic.label(call) };
        let target = server.map(|server| format!("{server} · {action}")).unwrap_or(action);
        ToolLabel::new(IconName::Plug, call.verb("Calling", "Called", "Call failed"))
            .target(Some(Target::code(target)))
    }

    fn body(&self, call: &ToolCall, body: &Body, window: &mut Window, cx: &mut App) -> AnyElement {
        if describe(call).is_none() {
            return generic::body(call, body, window, cx);
        }
        let running = call.result.is_none();
        let arguments = body.keep("args-text", cx, |_| arguments(call)).as_ref().clone();
        let arguments = arguments.map(|text| {
            // Open while it runs, and closed again once there is a result.
            let name = if running { "arguments-running" } else { "arguments" };
            section(body, name, "Arguments", running, cx, |cx| {
                div().children(output(body, "args", &text, plain_text, false, false, cx))
            })
        });
        let payload = call.result.as_ref().or(call.partial.as_ref());
        let result = call.result.as_ref();
        let images = result.and_then(|result| images(body, &result.content, MAX_IMAGE, window, cx));
        let text = body.keep("output-text", cx, |_| {
            let text = payload.map(|payload| payload.text()).unwrap_or_default();
            if running { text } else { indent_json(text) }
        });
        let output =
            output(body, "output", &text, plain_text, running, call.has_failed(), cx).or_else(|| {
                let none = match () {
                    () if running => call.status.is_active().then_some("Running…"),
                    () if images.is_some() => None,
                    () if call.has_failed() => Some("Failed (no output)"),
                    () => Some("No output"),
                };
                none.map(|none| note(none, cx).into_any_element())
            });
        body_card(cx)
            .child(v_flex().gap_2().children(arguments).children(images).children(output))
            .into_any_element()
    }
}

/// What the server's tool is called with, as it is shown. None without any, and for what else the
/// gateway does.
fn arguments(call: &ToolCall) -> Option<SharedString> {
    let is_call = call.name.starts_with(MCP_PREFIX) || call.arg("tool").is_some_and(|tool| !tool.is_empty());
    let args = call.args.get("args").filter(|_| is_call)?;
    // Some models send them as a string of JSON.
    let parsed = args.as_str().and_then(|text| serde_json::from_str::<Value>(text).ok());
    match parsed.as_ref().unwrap_or(args) {
        Value::Null => None,
        Value::Object(fields) if fields.is_empty() => None,
        Value::Array(items) if items.is_empty() => None,
        Value::String(text) => (!text.is_empty()).then(|| text.clone().into()),
        args => serde_json::to_string_pretty(args).ok().map(Into::into),
    }
}

/// A text that is JSON, indented; another as it is.
fn indent_json(text: Arc<str>) -> Arc<str> {
    if !text.trim_start().starts_with(['[', '{']) {
        return text;
    }
    let json = serde_json::from_str::<Value>(&text).and_then(|json| serde_json::to_string_pretty(&json));
    json.map(Into::into).unwrap_or(text)
}

/// The server and the tool called there, or what the gateway is asked to do. None when a server's tool
/// isn't named.
fn describe(call: &ToolCall) -> Option<(Option<String>, String)> {
    let detail = |key: &str| Some(call.details()?.get(key)?.as_str()?.to_owned());
    let arg = |key: &str| call.arg(key).filter(|value| !value.is_empty()).map(str::to_owned);
    let resolved = || detail("tool").or_else(|| detail("requestedTool"));
    if let Some(server) = call.name.strip_prefix(MCP_PREFIX) {
        let server = detail("server").unwrap_or_else(|| server.to_owned());
        return Some((Some(server), call.arg("tool").map(str::to_owned).or_else(resolved)?));
    }
    let server = detail("server").or_else(|| arg("server"));
    let on = |action: String| Some((server.clone(), action));
    if let Some(tool) = arg("tool") {
        return on(resolved().unwrap_or(tool));
    }
    if let Some(action) = arg("action") {
        return on(action);
    }
    if let Some(server) = arg("connect") {
        return Some((Some(server), "connect".into()));
    }
    if let Some(tool) = arg("describe") {
        return on(format!("describe {tool}"));
    }
    if let Some(query) = arg("search") {
        return on(format!("search \"{query}\""));
    }
    if let Some(server) = arg("instructions") {
        return Some((Some(server), "instructions".into()));
    }
    let action = if server.is_some() { "list tools" } else { "status" };
    on(action.into())
}

#[cfg(test)]
mod tests {
    use pi_code_client::turns::CallStatus::{Done, Failed, Running};
    use serde_json::json;

    use super::super::testing::{call, line, with_result};
    use super::{arguments, indent_json};

    #[test]
    fn the_line_names_the_server_and_the_tool() {
        for (name, args, status, expected) in [
            ("mcp__files", json!({ "tool": "list" }), Done, "Called files · list"),
            ("mcp__files", json!({}), Done, "mcp__files"),
            ("mcp__", json!({}), Done, "mcp__"),
            ("mcp", json!({ "tool": "get", "server": "docs" }), Running, "Calling docs · get"),
            ("mcp", json!({ "search": "issues" }), Done, "Called search \"issues\""),
            ("mcp", json!({ "server": "docs" }), Done, "Called docs · list tools"),
            ("mcp", json!({}), Failed, "Call failed status"),
            ("mcp", json!({ "connect": "docs" }), Done, "Called docs · connect"),
            ("mcp", json!({ "describe": "get" }), Done, "Called describe get"),
            // A server's tool that is offered by its own name.
            ("mcp__files__list", json!({ "path": "src" }), Done, "mcp__files__list src"),
            ("files_list", json!({ "path": "src" }), Done, "files_list src"),
            ("tool_search", json!({ "query": "files" }), Running, "tool_search files"),
        ] {
            assert_eq!(line(&call(name, args, status)), expected);
        }
        let details = json!({ "server": "docs", "tool": "get_page" });
        let found = with_result(call("mcp", json!({ "tool": "get" }), Done), "", details);
        assert_eq!(line(&found), "Called docs · get_page");
    }

    #[test]
    fn the_arguments_are_those_of_the_servers_tool() {
        let shown = |name: &str, args| arguments(&call(name, args, Done)).map(|text| text.to_string());
        let args = json!({ "tool": "get", "args": { "id": 1 } });
        for name in ["mcp", "mcp__docs"] {
            assert_eq!(shown(name, args.clone()).as_deref(), Some("{\n  \"id\": 1\n}"));
        }
        let text = |args: &str| shown("mcp", json!({ "tool": "get", "args": args }));
        assert_eq!(text("{\"id\":1}"), shown("mcp", args));
        assert_eq!(text("id=1").as_deref(), Some("id=1"));
        for none in [json!({}), json!([]), json!(null), json!(""), json!("{}")] {
            assert_eq!(shown("mcp", json!({ "tool": "get", "args": none })), None);
        }
        assert_eq!(shown("mcp", json!({ "search": "x", "args": { "id": 1 } })), None);
    }

    #[test]
    fn a_result_that_is_json_is_indented() {
        for (text, expected) in [
            (" {\"a\":[1]}", "{\n  \"a\": [\n    1\n  ]\n}"),
            ("[] and more", "[] and more"),
            ("{\"a\":", "{\"a\":"),
            ("plain", "plain"),
            ("1", "1"),
        ] {
            assert_eq!(&*indent_json(text.into()), expected);
        }
    }
}
