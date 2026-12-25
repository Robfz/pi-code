//! The entries between messages and answers: `!` commands, extension messages, summaries and changed
//! settings.

use gpui_kit::assets::IconName;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::protocol::BashExecution;
use pi_code_client::turns::EntryView;

use super::RowContext;
use crate::ansi::terminal_text;
use crate::format;
use crate::tools::parts::{note, output};
use crate::tools::{Body, NamedText, custom_messages};
use crate::views::look::{Look, MICRO};
use crate::views::{StepLine, body_card, selectable};
use crate::visible::visible;

const SUMMARY: &str = "summary";

/// The Markdown the entry shows, as `ToolRenderer::markdown` names it.
pub fn markdown(view: EntryView, is_open: bool, body: &Body, cx: &App) -> Vec<NamedText> {
    match view {
        EntryView::Custom(message) => custom_messages::markdown(message, body, cx),
        EntryView::Compaction { summary, .. } | EntryView::BranchSummary { summary } if is_open => {
            vec![(SUMMARY.into(), summary.clone().into())]
        }
        _ => Vec::new(),
    }
}

pub fn render(row: &RowContext, view: EntryView, window: &mut Window, cx: &mut App) -> AnyElement {
    match view {
        EntryView::Bash(run) => bash(row, run, false, cx),
        EntryView::Custom(message) => custom_messages::card(message, &row.body, window, cx),
        EntryView::Compaction { tokens_before, summary } => {
            let label = format!("Context compacted ({} tokens)", format::tokens(tokens_before));
            divider(row, label, summary.clone().into(), cx)
        }
        EntryView::BranchSummary { summary } => {
            divider(row, "Branch summary".into(), summary.clone().into(), cx)
        }
        EntryView::ModelChange { provider, model_id } => {
            note(format!("Model · {provider}/{model_id}"), cx).text_center().into_any_element()
        }
        EntryView::ThinkingLevel { level } => {
            note(format!("Thinking · {level}"), cx).text_center().into_any_element()
        }
    }
}

/// A line across the column that opens to a summary.
fn divider(row: &RowContext, label: String, summary: SharedString, cx: &App) -> AnyElement {
    let look = Look::of(cx);
    let hairline = || div().flex_1().h_px().bg(look.hairline);
    let label = SharedString::from(label);
    let middle = div().flex_none().text_size(MICRO).child(label.clone());
    let across = div().flex().flex_1().items_center().gap_3();
    let line =
        StepLine::new(row.key.clone(), label).child(across.child(hairline()).child(middle).child(hairline()));
    let summary = row
        .is_open()
        .then(|| div().pb_2().child(body_card(cx).child(row.body.markdown(SUMMARY, summary, cx))));
    v_flex().w_full().child(row.line(line)).children(summary).into_any_element()
}

/// A `!` command over its output; muted when the agent doesn't see it (`!!`).
pub fn bash(row: &RowContext, bash: &BashExecution, running: bool, cx: &mut App) -> AnyElement {
    let look = Look::of(cx);
    let sign = if bash.exclude_from_context { "!!" } else { "$" };
    let command = visible(format!("{sign} {}", bash.command.replace('\n', " ")));
    let status = match bash.exit_code {
        _ if running => Some(("running…".into(), look.foreground)),
        _ if bash.cancelled => Some(("cancelled".into(), look.muted)),
        Some(code) if code != 0 => Some((format!("exit {code}"), look.error_text)),
        _ => None,
    };
    let name = [Some(&*command), status.as_ref().map(|(status, _)| status.as_str())];
    let line = StepLine::new(row.key.clone(), name.into_iter().flatten().collect::<Vec<_>>().join(" "))
        .icon(IconName::SquareTerminal)
        .child(look.mono(div()).min_w_0().truncate().text_color(look.subtle).child(command.clone()))
        .children(status.map(|(status, color)| div().flex_none().text_color(color).child(status)));
    let output = row.is_open().then(|| {
        let path = bash.full_output_path.as_ref().map(|path| format!(" · full output in {path}"));
        let note = format!("Output truncated{}", path.unwrap_or_default()).into();
        let output = output(&row.body, "output", &bash.output, terminal_text, running, false, cx);
        let card = body_card(cx).flex().flex_col().gap_2().children(output);
        // For its path.
        let note = || selectable(&row.body.id("cut"), &note).text_size(MICRO).text_color(look.muted);
        div().pb_2().child(card.when(bash.truncated, |card| card.child(note())))
    });
    v_flex()
        .w_full()
        .when(bash.exclude_from_context, |row| row.opacity(0.6))
        .child(row.line(line))
        .children(output)
        .into_any_element()
}
