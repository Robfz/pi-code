//! What the model thought: a line that opens to the text, and its latest line while it goes on.

use gpui_kit::assets::IconName;
use gpui_kit::component::v_flex;
use gpui_kit::*;
use pi_code_client::turns::Thinking;

use super::RowContext;
use crate::format;
use crate::views::look::{INSET, LABEL_COLUMN, Look, STEP, STEP_LINE};
use crate::views::{StepLine, selectable};

pub fn render(row: &RowContext, thinking: &Thinking, cx: &App) -> AnyElement {
    let look = Look::of(cx);
    let verb = |verb: &'static str, color: Hsla| {
        div().flex_none().font_weight(FontWeight::MEDIUM).text_color(color).child(verb)
    };
    let line = |name: String| StepLine::new(row.key.clone(), name);
    if thinking.redacted {
        let name = "Thought (redacted)";
        let line = line(name.into()).icon(IconName::Lightbulb).child(verb(name, look.subtle));
        return line.into_any_element();
    }
    let line = if thinking.live {
        row.working(line("Thinking".into()), cx).child(verb("Thinking", look.foreground))
    } else {
        let recorded = || row.store.read(cx).session()?.live.thinking_ms.get(row.key.as_str()).copied();
        let duration =
            thinking.duration_ms.or_else(recorded).map(|ms| format!("for {}", format::seconds(ms)));
        let name = format!("Thought {}", duration.as_deref().unwrap_or_default());
        line(name.trim_end().into())
            .icon(IconName::Lightbulb)
            .child(verb("Thought", look.subtle))
            .children(duration)
    };
    let under = div().pl(LABEL_COLUMN).text_size(STEP).line_height(STEP_LINE);
    let under = if row.is_open() {
        let text = thinking.text.trim().to_owned().into();
        Some(under.pr_10().pb_2().text_color(look.muted).child(selectable(&row.body.id("text"), &text)))
    } else {
        let latest = thinking.text.lines().rev().map(str::trim).find(|line| !line.is_empty());
        let latest = latest.filter(|_| thinking.live).map(|line| line.to_owned());
        latest
            .map(|latest| under.mt(px(-8.)).mb_1().pr(INSET).truncate().text_color(look.faint).child(latest))
    };
    v_flex().w_full().child(row.line(line)).children(under).into_any_element()
}
