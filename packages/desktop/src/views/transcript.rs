//! The open conversation's rows.

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::text::TextView;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::live::ToolStatus;

use crate::rows::RowKind;
use crate::store::Store;

pub struct Transcript {
    store: Entity<Store>,
}

impl Transcript {
    pub fn new(store: Entity<Store>, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        Self { store }
    }

    fn render_row(&self, ix: usize, cx: &App) -> AnyElement {
        let Some(conversation) = &self.store.read(cx).conversation else { return div().into_any_element() };
        let Some(row) = conversation.row(ix) else { return div().into_any_element() };
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let markdown = |text: &SharedString| match conversation.streamed_view(&row.key) {
            Some(view) => TextView::new(view),
            None => TextView::markdown(row.key.clone(), text.clone()),
        };
        let toggle = {
            let (store, key) = (self.store.clone(), row.key.clone());
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                let key = key.clone();
                store.update(cx, |store, cx| store.toggle(ix, key, cx));
            }
        };
        let expanded = conversation.is_expanded(&row.key);
        let arrow = if expanded { "▾" } else { "▸" };
        let summary_line = || {
            h_flex()
                .id(SharedString::from(format!("{}:toggle", row.key)))
                .gap_2()
                .text_sm()
                .cursor_pointer()
                .child(div().flex_none().text_color(muted).child(arrow))
        };
        let body = match &row.kind {
            RowKind::User { text, images } => v_flex()
                .p_3()
                .rounded_lg()
                .bg(theme.secondary)
                .child(text.clone())
                .when(*images > 0, |el| {
                    el.child(div().text_xs().text_color(muted).child(format!("{images} image(s), not shown")))
                })
                .into_any_element(),
            RowKind::Text { text } => markdown(text).into_any_element(),
            RowKind::Thinking { text, live } => v_flex()
                .gap_1()
                .text_color(muted)
                .child(summary_line().on_click(toggle).child(if *live { "Thinking…" } else { "Thought" }))
                .when(expanded, |el| el.child(div().pl_5().text_sm().child(text.clone())))
                .into_any_element(),
            RowKind::Tool { name, summary, args } => {
                let outcome = conversation.outcome(&row.key);
                let (label, color) = match outcome.as_ref().map(|o| o.status) {
                    Some(ToolStatus::Running) => ("running", theme.info),
                    Some(ToolStatus::Done) => ("", muted),
                    Some(ToolStatus::Error) => ("failed", theme.danger),
                    None => ("", muted),
                };
                let duration = outcome.as_ref().and_then(|o| o.duration_ms).filter(|ms| *ms >= 1000.);
                v_flex()
                    .gap_1()
                    .child(
                        summary_line()
                            .on_click(toggle)
                            .child(div().flex_none().font_weight(FontWeight::MEDIUM).child(name.clone()))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_color(muted)
                                    .child(summary.clone()),
                            )
                            .child(div().flex_none().text_color(color).child(label))
                            .children(duration.map(|ms| {
                                div()
                                    .flex_none()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(format!("{:.1}s", ms / 1000.))
                            })),
                    )
                    .when(expanded, |el| {
                        let patch = outcome.as_ref().and_then(|o| o.patch.clone());
                        let input = match &patch {
                            Some(patch) => fence("diff", patch),
                            None => fence("json", args),
                        };
                        let output = outcome.as_ref().map(|o| o.output.clone()).filter(|o| !o.is_empty());
                        let images = outcome.as_ref().map_or(0, |o| o.images);
                        el.child(TextView::markdown(SharedString::from(format!("{}:in", row.key)), input))
                            .children(output.map(|output| {
                                TextView::markdown(
                                    SharedString::from(format!("{}:out", row.key)),
                                    fence("", &output),
                                )
                            }))
                            .when(images > 0, |el| {
                                el.child(
                                    div()
                                        .text_xs()
                                        .text_color(muted)
                                        .child(format!("{images} image(s), not shown")),
                                )
                            })
                    })
                    .into_any_element()
            }
            RowKind::Bash { command, output, failed } => v_flex()
                .gap_1()
                .child(
                    div()
                        .text_sm()
                        .font_family(theme.mono_font_family.clone())
                        .when(*failed, |el| el.text_color(theme.danger))
                        .child(format!("$ {command}")),
                )
                .child(TextView::markdown(row.key.clone(), fence("", output)))
                .into_any_element(),
            RowKind::Error { text } => {
                div().text_sm().text_color(theme.danger).child(text.clone()).into_any_element()
            }
            RowKind::Note { text } => {
                div().text_xs().text_color(muted).child(text.clone()).into_any_element()
            }
        };
        h_flex()
            .w_full()
            .justify_center()
            .px_6()
            .py_1p5()
            .child(div().w_full().max_w(px(820.)).min_w_0().child(body))
            .into_any_element()
    }
}

#[cfg(test)]
thread_local! {
    /// How often a transcript was rendered in this test.
    pub static RENDERS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A fenced code block whose fence is longer than any run of backticks in `text`.
fn fence(language: &str, text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let ticks = "`".repeat(longest.max(2) + 1);
    format!("{ticks}{language}\n{text}\n{ticks}")
}

impl Render for Transcript {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        RENDERS.set(RENDERS.get() + 1);
        let this = cx.entity();
        let area = div().size_full();
        let Some(conversation) = &self.store.read(cx).conversation else { return area };
        let rows = list(conversation.list.clone(), move |ix, _, cx| this.read(cx).render_row(ix, cx));
        area.vertical_scrollbar(&conversation.list).child(rows.size_full())
    }
}
