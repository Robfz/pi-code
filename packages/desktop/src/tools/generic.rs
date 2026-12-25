//! Tools without a renderer of their own: the name, the first string argument as a hint, and a body
//! with the arguments and the output as text and images.

use gpui_kit::assets::IconName;
use gpui_kit::component::v_flex;
use gpui_kit::*;
use pi_code_client::turns::CallStatus;
use serde_json::Value;

use super::parts::{MAX_IMAGE, note, output, section};
use super::{Body, Target, ToolCall, ToolLabel, ToolRenderer, truncate};
use crate::ansi::plain_text;
use crate::views::body_card;
use crate::views::images::images;

pub struct Generic;

impl ToolRenderer for Generic {
    fn label(&self, call: &ToolCall) -> ToolLabel {
        let name = if call.name.is_empty() { "tool" } else { &*call.name };
        let verb = if call.has_failed() { format!("{name} failed") } else { name.to_owned() };
        let mut hints = call.args.as_object().into_iter().flat_map(|args| args.values());
        let hint = hints.find_map(|value| value.as_str().filter(|text| !text.trim().is_empty()));
        ToolLabel::new(IconName::Wrench, verb).target(hint.map(|hint| Target::Text(truncate(hint, 80))))
    }

    fn opens_while_running(&self) -> bool {
        true
    }
}

pub fn body(call: &ToolCall, body: &Body, window: &mut Window, cx: &mut App) -> AnyElement {
    let streaming = call.status == CallStatus::Streaming;
    let arguments = (call.args_text.as_ref().is_some_and(|text| !text.is_empty())
        || has_arguments(&call.args))
    .then(|| {
        // Open while they stream in, and closed again once they are complete.
        let name = if streaming { "arguments-streaming" } else { "arguments" };
        section(body, name, "Arguments", streaming, cx, |cx| {
            let text = body.keep("args-text", cx, |_| match &call.args_text {
                Some(text) => text.to_string(),
                None => serde_json::to_string_pretty(&call.args).unwrap_or_default(),
            });
            div().children(output(body, "args", &text, plain_text, streaming, false, cx))
        })
    });
    let payload = call.result.as_ref().or(call.partial.as_ref());
    let images = payload.and_then(|payload| images(body, &payload.content, MAX_IMAGE, window, cx));
    let text = payload.map(|payload| payload.text()).unwrap_or_default();
    let output = output(body, "output", &text, plain_text, call.result.is_none(), call.has_failed(), cx)
        .or_else(|| {
            let none = if call.has_failed() { "Failed (no output)" } else { "No output" };
            (call.result.is_some() && images.is_none()).then(|| note(none, cx).into_any_element())
        });
    body_card(cx)
        .child(v_flex().gap_2().children(arguments).children(images).children(output))
        .into_any_element()
}

fn has_arguments(args: &Value) -> bool {
    match args {
        Value::Null => false,
        Value::Object(fields) => !fields.is_empty(),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use pi_code_client::turns::CallStatus::{Done, Failed, Running};
    use serde_json::json;

    use super::super::testing::{call, line};

    #[test]
    fn a_tool_without_a_renderer_goes_by_its_name() {
        let args = json!({ "count": 2, "note": " ", "path": "a.ts", "other": "b" });
        assert_eq!(line(&call("mystery", args.clone(), Running)), "mystery a.ts");
        assert_eq!(line(&call("mystery", args, Failed)), "mystery failed a.ts");
        assert_eq!(line(&call("", json!({}), Done)), "tool");
    }
}
