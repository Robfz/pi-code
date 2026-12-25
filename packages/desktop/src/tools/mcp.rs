//! The MCP adapter's tools: the `mcp` gateway, and `mcp__<server>`, whose arguments name the tool.

use gpui_kit::assets::IconName;
use pi_code_client::tool_result::MCP_PREFIX;

use super::{Target, ToolCall, ToolLabel, ToolRenderer, generic};

pub struct Mcp;

impl ToolRenderer for Mcp {
    fn label(&self, call: &ToolCall) -> ToolLabel {
        let Some((server, action)) = describe(call) else { return generic::Generic.label(call) };
        let target = server.map(|server| format!("{server} · {action}")).unwrap_or(action);
        ToolLabel::new(IconName::Plug, call.verb("Calling", "Called", "Call failed"))
            .target(Some(Target::code(target)))
    }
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
        ] {
            assert_eq!(line(&call(name, args, status)), expected);
        }
        let details = json!({ "server": "docs", "tool": "get_page" });
        let found = with_result(call("mcp", json!({ "tool": "get" }), Done), "", details);
        assert_eq!(line(&found), "Called docs · get_page");
    }
}
