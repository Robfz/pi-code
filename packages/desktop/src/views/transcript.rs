//! The open conversation's rows.

use gpui_kit::base::SelectableText;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::text::{TextView, TextViewState};
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::live::ToolStatus;

use super::{column, text_tone};
use crate::rows::RowKind;
use crate::store::Store;

/// `TextView` parses a longer text in the background, and is empty meanwhile: in bytes.
const LONG: usize = 4096;
/// Long texts are parsed this many rows ahead of the viewport.
const AHEAD: usize = 40;

/// Plain text that is selected and copied as it is, along with the texts of the rows around it.
fn selectable(id: &SharedString, text: &SharedString) -> Div {
    div().cursor_text().child(SelectableText::new(id.clone(), text.clone()).in_paint_order())
}

pub struct Transcript {
    store: Entity<Store>,
}

impl Transcript {
    pub fn new(store: Entity<Store>, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        Self { store }
    }

    /// Holds the views of the long texts in the row at `ix`, brought up to them.
    fn hold_views(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(conversation) = &self.store.read(cx).conversation else { return };
        let texts = conversation.texts(ix).into_iter().map(|(key, text)| {
            let view = conversation.view(&key).cloned();
            (key, text, view)
        });
        for (key, text, view) in texts.collect::<Vec<_>>() {
            let view = match view {
                Some(view) => {
                    view.update(cx, |view, cx| view.set_text(&text, cx));
                    view
                }
                None if text.len() > LONG => {
                    let view = cx.new(|cx| TextViewState::markdown(&text, cx));
                    // A row out of sight is measured again too, once its text is parsed.
                    cx.observe(&view, |_, _, cx| cx.notify()).detach();
                    view
                }
                None => continue,
            };
            self.store.update(cx, |store, _| {
                if let Some(conversation) = &mut store.conversation {
                    conversation.hold_view(ix, key, view);
                }
            });
        }
    }

    fn render_row(&self, ix: usize, cx: &App) -> AnyElement {
        let Some(conversation) = &self.store.read(cx).conversation else { return div().into_any_element() };
        let Some(row) = conversation.row(ix) else { return div().into_any_element() };
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let texts = conversation.texts(ix).into_iter().map(|(key, text)| match conversation.view(&key) {
            Some(view) => TextView::new(view),
            None => TextView::markdown(key, text),
        });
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
                .child(selectable(&row.key, text))
                .when(*images > 0, |el| {
                    el.child(div().text_xs().text_color(muted).child(format!("{images} image(s), not shown")))
                })
                .into_any_element(),
            RowKind::Text { .. } => div().children(texts).into_any_element(),
            RowKind::Thinking { text, live } => v_flex()
                .gap_1()
                .text_color(muted)
                .child(summary_line().on_click(toggle).child(if *live { "Thinking…" } else { "Thought" }))
                .when(expanded, |el| el.child(selectable(&row.key, text).pl_5().text_sm()))
                .into_any_element(),
            RowKind::Tool { name, summary, .. } => {
                let outcome = conversation.outcome(&row.key);
                let (label, color) = match outcome.as_ref().map(|o| o.status) {
                    Some(ToolStatus::Running) => ("running", theme.info),
                    Some(ToolStatus::Done) => ("", muted),
                    Some(ToolStatus::Error) => ("failed", text_tone(theme.danger, cx)),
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
                        let images = outcome.as_ref().map_or(0, |o| o.images);
                        el.children(texts).when(images > 0, |el| {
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
            RowKind::Bash { command, failed, .. } => v_flex()
                .gap_1()
                .child(
                    div()
                        .text_sm()
                        .font_family(theme.mono_font_family.clone())
                        .when(*failed, |el| el.text_color(text_tone(theme.danger, cx)))
                        .child(format!("$ {command}")),
                )
                .children(texts)
                .into_any_element(),
            RowKind::Error { text } => selectable(&row.key, text)
                .text_sm()
                .text_color(text_tone(theme.danger, cx))
                .into_any_element(),
            RowKind::Note { text } => {
                selectable(&row.key, text).text_xs().text_color(muted).into_any_element()
            }
        };
        column(body).py_1p5().into_any_element()
    }
}

impl Render for Transcript {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        super::renders::count(&super::renders::TRANSCRIPT);
        let this = cx.entity();
        let area = div().size_full().on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
            let delta = event.delta.pixel_delta(window.line_height()).y;
            this.store.update(cx, |store, _| {
                if let Some(conversation) = store.conversation.as_mut().filter(|_| delta != px(0.)) {
                    conversation.scrolled_down = delta < px(0.);
                }
            });
        }));
        self.store.update(cx, |store, _| {
            if let Some(conversation) = &mut store.conversation {
                conversation.release_far_views();
            }
        });
        let Some(conversation) = &self.store.read(cx).conversation else { return area };
        let list_state = conversation.list.clone();
        let top = list_state.logical_scroll_top().item_ix;
        for ix in top.saturating_sub(AHEAD)..(top + AHEAD).min(list_state.item_count()) {
            self.hold_views(ix, cx);
        }
        let rows = list(list_state.clone(), move |ix, _, cx| {
            this.update(cx, |this, cx| this.hold_views(ix, cx));
            this.read(cx).render_row(ix, cx)
        });
        area.vertical_scrollbar(&list_state).child(rows.size_full())
    }
}
