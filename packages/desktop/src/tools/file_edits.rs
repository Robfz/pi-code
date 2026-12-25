//! `edit` and `write`: a line while they run or when they failed, then a card with the change.

use gpui_kit::assets::IconName;
use gpui_kit::base::SelectableText;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::patch::{count_lines, line_count};
use pi_code_client::paths::{cwd_relative, split_path};
use pi_code_client::turns::{CallStatus, FileCounts};

use super::{Body, Target, ToolCall, ToolLabel, ToolRenderer, generic, plural};
use crate::views::hoverable;
use crate::views::look::{ICON, INSET, LABEL_COLUMN, LEAD_GAP, Look, META, MICRO, ROW};

/// A patch of up to this many lines shows whole; of a longer one, the first `PREVIEW_LINES`.
const PREVIEW_MAX_LINES: usize = 12;
const PREVIEW_LINES: usize = 8;

/// The section of a card that shows the rest of a long patch.
const FULL: &str = "full";

pub struct Edit;

impl ToolRenderer for Edit {
    fn label(&self, call: &ToolCall) -> ToolLabel {
        let counts = patch(call).map(count_lines);
        ToolLabel::new(IconName::FilePen, call.verb("Editing", "Edited", "Edit failed"))
            .target(call.path().map(|path| Target::Path(path.to_owned())))
            .meta(counts.map(|counts| format!("+{} −{}", counts.additions, counts.deletions)))
    }

    fn is_card(&self, call: &ToolCall) -> bool {
        call.path().is_some() && patch(call).is_some()
    }

    fn body(&self, call: &ToolCall, body: &Body, window: &mut Window, cx: &mut App) -> AnyElement {
        match patch(call).filter(|_| self.is_card(call)) {
            Some(patch) => diff_card(IconName::FilePen, call, &Change::from_patch(patch), body, cx),
            None => generic::body(call, body, window, cx),
        }
    }
}

pub struct Write;

impl ToolRenderer for Write {
    fn label(&self, call: &ToolCall) -> ToolLabel {
        let lines = call.arg("content").map(line_count);
        ToolLabel::new(IconName::FilePlus, call.verb("Writing", "Wrote", "Write failed"))
            .target(call.path().map(|path| Target::Path(path.to_owned())))
            .meta(lines.map(|count| format!("· {}", plural(count, "line", "lines"))))
    }

    fn is_card(&self, call: &ToolCall) -> bool {
        call.path().is_some() && written(call).is_some()
    }

    fn body(&self, call: &ToolCall, body: &Body, window: &mut Window, cx: &mut App) -> AnyElement {
        match written(call).filter(|_| self.is_card(call)) {
            Some(content) => diff_card(IconName::FilePlus, call, &Change::from_content(content), body, cx),
            None => generic::body(call, body, window, cx),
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

/// What a card shows of a change.
struct Change<'a> {
    text: &'a str,
    /// The text is the file's content, all of it added, and not a patch.
    is_content: bool,
    counts: FileCounts,
    /// Lines of the patch, hunk headers aside.
    lines: usize,
}

impl<'a> Change<'a> {
    fn from_patch(patch: &'a str) -> Self {
        let text = patch.find("@@").map_or(patch, |start| &patch[start..]);
        let lines = text.lines().filter(|line| !line.starts_with(['@', '\\'])).count();
        Self { text, is_content: false, counts: count_lines(patch), lines }
    }

    fn from_content(text: &'a str) -> Self {
        let lines = line_count(text);
        Self { text, is_content: true, counts: FileCounts { additions: lines, deletions: 0 }, lines }
    }

    fn is_long(&self) -> bool {
        self.lines > PREVIEW_MAX_LINES
    }

    /// The lines shown of the change: the first ones, unless all are asked for.
    fn shown(&self, all: bool) -> impl Iterator<Item = String> {
        let is_preview = self.is_long() && !all;
        let header = usize::from(!self.is_content);
        let mark = if self.is_content { "+" } else { "" };
        let shown = if is_preview { PREVIEW_LINES + header } else { usize::MAX };
        self.text.lines().take(shown).map(move |line| format!("{mark}{line}"))
    }

    /// The lines as one text, coloured by what they are.
    fn render(&self, all: bool, id: SharedString, look: &Look) -> impl IntoElement + use<> {
        let mut text = String::new();
        let mut colors = Vec::new();
        for line in self.shown(all) {
            let start = text.len();
            text.push_str(&line);
            let color = match line.as_bytes().first() {
                Some(b'+') => Some(look.added),
                Some(b'-') => Some(look.removed),
                Some(b'@') => Some(look.faint),
                _ => None,
            };
            colors.extend(color.map(|color| (start..text.len(), HighlightStyle::color(color))));
            text.push('\n');
        }
        text.pop();
        let text = SelectableText::new(id, text).highlights(colors).in_paint_order();
        look.mono(div()).cursor_text().px(INSET).pb_2().text_color(look.subtle).child(text)
    }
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
                .child(look.mono(div()).flex_none().font_weight(FontWeight::MEDIUM).child(name.to_owned()))
                .child(
                    div().min_w_0().truncate().text_size(MICRO).text_color(look.faint).child(dir.to_owned()),
                ),
        )
        .child(diff_counts(change.counts, cx));
    let is_full = body.is_open(FULL, false, cx);
    let rest = change.is_long().then(|| {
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
                line.child(div().text_color(look.faint).child(plural(change.lines, "line", "lines")))
            })
            .child(Icon::new(icon).size(ICON).text_color(look.faint));
        hoverable(line, cx)
    });
    let card = v_flex().w_full().overflow_hidden().rounded(px(16.)).bg(look.fill);
    card.child(header).child(change.render(is_full, body.id("diff"), &look)).children(rest).into_any_element()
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
