//! `edit` and `write`: a line while they run or when they failed, then a card with the change.

mod diff;

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::patch::{count_lines, line_count};
use pi_code_client::paths::{cwd_relative, split_path};
use pi_code_client::turns::{CallStatus, FileCounts};
use serde_json::Value;

use super::builtin::{error, note_body};
use super::{Body, Target, ToolCall, ToolLabel, ToolRenderer, plural};
use crate::views::lines::Lines;
use crate::views::look::{ICON, INSET, LABEL_COLUMN, LEAD_GAP, Look, META, MICRO, ROW};
use crate::views::{body_card, hoverable};
use crate::visible::visible;

/// A change of up to this many lines shows whole; of a longer one, the first `PREVIEW_LINES`.
const PREVIEW_MAX_LINES: usize = 12;
const PREVIEW_LINES: usize = 8;

/// The section of a card that shows the rest of a long change.
const FULL: &str = "full";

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

    fn is_card(&self, call: &ToolCall) -> bool {
        call.path().is_some() && patch(call).is_some()
    }

    fn body(&self, call: &ToolCall, body: &Body, _: &mut Window, cx: &mut App) -> AnyElement {
        let path = call.path().unwrap_or_default();
        if let Some(patch) = patch(call) {
            let change = body.keep("change", cx, |_| diff::from_patch(patch, path));
            return match self.is_card(call) {
                true => diff_card(IconName::FilePen, call, &change, body, cx),
                false => diff_body(&change, body, cx),
            };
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

    fn is_card(&self, call: &ToolCall) -> bool {
        call.path().is_some() && written(call).is_some()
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
        let change = body.keep("change", cx, |_| diff::from_content(content, path));
        match self.is_card(call) {
            true => diff_card(IconName::FilePlus, call, &change, body, cx),
            false => diff_body(&change, body, cx),
        }
    }
}

/// The patch of an `edit` that is done.
fn patch(call: &ToolCall) -> Option<&str> {
    let patch = call.details().filter(|_| call.status == CallStatus::Done)?.get("patch")?;
    patch.as_str().filter(|patch| !patch.is_empty())
}

/// What a `write` that is done wrote.
fn written(call: &ToolCall) -> Option<&str> {
    call.arg("content").filter(|content| call.status == CallStatus::Done && !content.is_empty())
}

/// How many replacements an `edit` makes.
fn edit_count(args: &Value) -> usize {
    match args.get("edits").and_then(Value::as_array) {
        Some(edits) => edits.len(),
        None => usize::from(["oldText", "old_string"].iter().any(|key| args[key].is_string())),
    }
}

/// The lines of a change, and how much it is.
type Change = (Rc<Lines>, FileCounts);

/// The change under the line of a call that isn't a card.
fn diff_body(change: &Change, body: &Body, cx: &App) -> AnyElement {
    body_card(cx).p_0().py_3().child(diff_lines(change, None, body, cx)).into_any_element()
}

/// The lines of the change, or as many of the first ones.
fn diff_lines(change: &Change, shown: Option<usize>, body: &Body, cx: &App) -> Div {
    let look = Look::of(cx);
    look.mono(div()).text_color(look.subtle).child(change.0.view(body.id("diff"), shown))
}

/// The file's icon, name, directory and counts over the change, whose end opens in place.
fn diff_card(icon: IconName, call: &ToolCall, change: &Change, body: &Body, cx: &App) -> AnyElement {
    let look = Look::of(cx);
    let path = call.path().unwrap_or_default();
    let (name, dir) = split_path(cwd_relative(path, &call.cwd));
    let header = h_flex()
        .h(ROW)
        .px(INSET)
        .gap(LEAD_GAP)
        .child(Icon::new(icon).size(ICON).text_color(look.muted))
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .gap_2()
                .child(
                    look.mono(div())
                        .flex_none()
                        .font_weight(FontWeight::MEDIUM)
                        .child(visible(name.to_owned())),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(MICRO)
                        .text_color(look.faint)
                        .child(visible(dir.to_owned())),
                ),
        )
        .child(diff_counts(change.1, cx));
    let is_full = body.is_open(FULL, false, cx);
    let is_long = change.0.len() > PREVIEW_MAX_LINES;
    let shown = (is_long && !is_full).then_some(PREVIEW_LINES);
    let rest = is_long.then(|| {
        let (label, icon) = match is_full {
            true => ("Show less", IconName::ChevronUp),
            false => ("Show full diff", IconName::ChevronRight),
        };
        let line = h_flex()
            .id(body.id(FULL))
            .role(Role::Button)
            .aria_label(label)
            .aria_expanded(is_full)
            .test_support()
            .h(ROW)
            .pl(LABEL_COLUMN)
            .pr(INSET)
            .gap_2()
            .text_size(META)
            .text_color(look.muted)
            .on_click(body.set_open(FULL, !is_full))
            .child(div().flex_1().child(label))
            .when(!is_full, |line| {
                line.child(div().text_color(look.faint).child(plural(change.0.len(), "line", "lines")))
            })
            .child(Icon::new(icon).size(ICON).text_color(look.faint));
        hoverable(line, cx)
    });
    let card = v_flex().w_full().overflow_hidden().rounded(px(16.)).bg(look.fill);
    // Room for the corners: what is in the card isn't cut to them.
    let lines = diff_lines(change, shown, body, cx).when(!is_long, |lines| lines.pb_3());
    card.child(header).child(lines).children(rest).into_any_element()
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
    use super::super::{ToolCall, renderer};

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

    #[test]
    fn a_finished_change_is_a_card() {
        let is_card = |call: &ToolCall| renderer(&call.name).is_card(call);
        let edit = |status| {
            let details = json!({ "patch": "@@ -1 +1 @@\n-a\n+b\n" });
            with_result(call("edit", json!({ "path": "a" }), status), "ok", details)
        };
        assert!(is_card(&edit(Done)) && !is_card(&edit(Failed)));
        assert!(!is_card(&call("edit", json!({ "path": "a" }), Done)), "without a patch");
        let write = |content: &str, status| call("write", json!({ "path": "a", "content": content }), status);
        assert!(is_card(&write("x", Done)));
        assert!(!is_card(&write("", Done)) && !is_card(&write("x", Running)));
    }
}
