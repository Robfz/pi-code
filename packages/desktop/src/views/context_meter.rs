//! How full the open conversation's context is and what the session cost; opens its stats.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::panels::main_width;
use super::session_dialogs;
use crate::format;
use crate::store::Store;

/// From this percentage the context counts as nearly full.
const HIGH: f64 = 80.;
/// Where the conversation is narrower than this only the percentage shows: the model's name needs the room.
const WIDE: Pixels = px(680.);

pub struct ContextMeter {
    store: Entity<Store>,
}

impl ContextMeter {
    pub fn new(store: Entity<Store>, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        Self { store }
    }
}

impl Render for ContextMeter {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(session) = self.store.read(cx).session() else { return div().into_any_element() };
        let theme = cx.theme();
        let stats = session.stats.as_ref();
        let percent = stats.and_then(|s| s.context_usage.as_ref()).and_then(|usage| usage.percent);
        let usage = match percent {
            Some(percent) => format!("{}% context", percent.round()),
            None => "Context ?".into(),
        };
        let spend = session.subagent_spend().map(format::cost);
        let cost = stats.map(|s| match &spend {
            Some(spend) => format!("{} (sa {spend})", format::cost(s.cost)),
            None => format::cost(s.cost),
        });
        let label = [Some(usage.clone()), cost.clone()].into_iter().flatten().collect::<Vec<_>>().join(", ");
        let color = if percent.is_some_and(|p| p >= HIGH) { theme.danger } else { theme.muted_foreground };
        Button::new("context-meter")
            .ghost()
            .small()
            .disabled(!session.is_ready())
            .accessibility_label(format!("Session stats: {label}"))
            .tooltip("Session stats")
            .child(h_flex().gap_2().text_xs().text_color(theme.muted_foreground).child(usage).when(
                main_width(window, cx) >= WIDE,
                |el| {
                    el.when_some(percent, |el, percent| {
                        let bar = Progress::new("context-bar").xsmall().value(percent as f32).color(color);
                        el.child(div().w(px(40.)).child(bar))
                    })
                    .children(cost.map(|cost| h_flex().gap_2().child("·").child(cost)))
                },
            ))
            .on_click(cx.listener(|this, _, window, cx| {
                session_dialogs::open_stats(&this.store, window, cx);
            }))
            .into_any_element()
    }
}
