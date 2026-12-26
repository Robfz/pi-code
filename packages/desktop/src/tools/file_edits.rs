//! `edit` and `write`: the file and how much changed, over the change.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::h_flex;
use gpui_kit::*;
use pi_code_client::patch::{count_lines, line_count};
use pi_code_client::paths::cwd_relative;
use pi_code_client::refs::CodeRef;
use pi_code_client::turns::{CallStatus, FileCounts};
use serde_json::Value;

use super::builtin::{error, note_body};
use super::{Body, Target, ToolCall, ToolLabel, ToolRenderer, plural};
use crate::views::lines::{CodeFont, LineSelection, Lines};
use crate::views::look::{Look, MICRO};
use crate::views::review::references::add_reference;
use crate::views::{body_card, diff};

pub struct Edit;

impl ToolRenderer for Edit {
    fn label(&self, call: &ToolCall) -> ToolLabel {
        let counts = patch(call).zip(call.result.as_ref()).map(|(patch, result)| {
            let [additions, deletions] = result.counts(|| {
                let FileCounts { additions, deletions } = count_lines(patch);
                [additions, deletions]
            });
            FileCounts { additions, deletions }
        });
        ToolLabel::new(IconName::FilePen, call.verb("Editing", "Edited", "Edit failed"))
            .target(call.path().map(|path| Target::Path(path.to_owned())))
            .meta(counts.map(|counts| format!("+{} −{}", counts.additions, counts.deletions)))
    }

    fn body(&self, call: &ToolCall, body: &Body, _: &mut Window, cx: &mut App) -> AnyElement {
        let path = call.path().unwrap_or_default();
        if let Some(patch) = patch(call) {
            let change = body.keep("change", cx, |_| diff::from_patch(patch).lines(path));
            return diff_body(&change, call, body, cx);
        }
        let Some(result) = &call.result else {
            let edits = match edit_count(&call.args) {
                0 => "Editing…".to_owned(),
                count => format!("Applying {}…", plural(count, "edit", "edits")),
            };
            return note_body(edits, cx);
        };
        if call.has_failed() {
            return error(call, body, cx);
        }
        let text = result.text();
        note_body(if text.is_empty() { "Edited".to_owned() } else { text.to_string() }, cx)
    }
}

pub struct Write;

impl ToolRenderer for Write {
    fn label(&self, call: &ToolCall) -> ToolLabel {
        let lines = call.arg("content").map(|content| match &call.result {
            Some(result) => result.counts(|| [line_count(content), 0])[0],
            None => line_count(content),
        });
        ToolLabel::new(IconName::FilePlus, call.verb("Writing", "Wrote", "Write failed"))
            .target(call.path().map(|path| Target::Path(path.to_owned())))
            .meta(lines.map(|count| format!("· {}", plural(count, "line", "lines"))))
    }

    fn body(&self, call: &ToolCall, body: &Body, _: &mut Window, cx: &mut App) -> AnyElement {
        if call.has_failed() && call.result.is_some() {
            return error(call, body, cx);
        }
        let Some(content) = call.arg("content") else { return note_body("Writing…", cx) };
        if content.is_empty() {
            return note_body("Empty file", cx);
        }
        let path = call.path().unwrap_or_default();
        let change = body.keep("change", cx, |_| diff::from_content(content).lines(path));
        diff_body(&change, call, body, cx)
    }
}

/// The patch of an `edit` that is done.
fn patch(call: &ToolCall) -> Option<&str> {
    let patch = call.details().filter(|_| call.status == CallStatus::Done)?.get("patch")?;
    patch.as_str().filter(|patch| !patch.is_empty())
}

/// How many replacements an `edit` makes.
fn edit_count(args: &Value) -> usize {
    match args.get("edits").and_then(Value::as_array) {
        Some(edits) => edits.len(),
        None => usize::from(["oldText", "old_string"].iter().any(|key| args[key].is_string())),
    }
}

/// The change. Lines picked by their numbers become a reference to the file as it is on disk: no commit has
/// what a call left, and later ones may have moved the lines.
fn diff_body(change: &Rc<Lines>, call: &ToolCall, body: &Body, cx: &App) -> AnyElement {
    let font = CodeFont::new(body.store.read(cx).preferences.read(cx).diff_font_size(), cx);
    let (store, path) = (body.store.clone(), cwd_relative(call.path().unwrap_or_default(), &call.cwd));
    let path = path.to_owned();
    let lines = change.view(body.id("diff")).font(font).on_pick(move |picked, window, cx| {
        let LineSelection { start, end, .. } = picked;
        add_reference(&store, &CodeRef { path: path.clone(), start, end, rev: None }, window, cx);
    });
    let lines = div().text_color(Look::of(cx).subtle).child(lines);
    body_card(cx).p_0().py_3().child(lines).into_any_element()
}

/// `+n −m`, without a side that is zero.
pub fn diff_counts(counts: FileCounts, cx: &App) -> impl IntoElement + use<> {
    let look = Look::of(cx);
    let count = |sign: &str, count: usize, color: Hsla| {
        (count > 0).then(|| div().text_color(color).child(format!("{sign}{count}")))
    };
    look.mono(h_flex())
        .flex_none()
        .gap_1()
        .text_size(MICRO)
        .font_weight(FontWeight::MEDIUM)
        .children(count("+", counts.additions, look.added))
        .children(count("−", counts.deletions, look.removed))
}

#[cfg(test)]
mod tests {
    use pi_code_client::turns::CallStatus::{Done, Failed, Running, Streaming};
    use serde_json::json;

    use super::super::testing::{call, line, with_result};

    #[test]
    fn the_line_says_what_changed() {
        for (status, edit, write) in [
            (Streaming, "Editing a.ts", "Writing a.ts · 2 lines"),
            (Running, "Editing a.ts", "Writing a.ts · 2 lines"),
            (Done, "Edited a.ts", "Wrote a.ts · 2 lines"),
            (Failed, "Edit failed a.ts", "Write failed a.ts · 2 lines"),
        ] {
            let args = json!({ "path": "a.ts", "content": "1\n2\n" });
            assert_eq!(line(&call("edit", args.clone(), status)), edit);
            assert_eq!(line(&call("write", args, status)), write);
        }
        let patch = json!({ "patch": "@@ -1,2 +1 @@\n-a\n-b\n+c\n" });
        assert_eq!(
            line(&with_result(call("edit", json!({ "path": "a" }), Done), "ok", patch)),
            "Edited a +1 −2"
        );
    }
}
