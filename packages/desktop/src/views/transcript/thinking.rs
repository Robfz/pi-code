//! What the model thought: a line that opens to the text, and has the latest of it while it goes on.

use gpui_kit::assets::IconName;
use gpui_kit::component::v_flex;
use gpui_kit::*;
use pi_code_client::turns::Thinking;

use super::RowContext;
use crate::format;
use crate::views::StepLine;
use crate::views::lines::Lines;
use crate::views::look::{LABEL_COLUMN, Look, STEP, STEP_LINE};

pub fn render(row: &RowContext, thinking: &Thinking, cx: &mut App) -> AnyElement {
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
        // Beside the verb: a line of its own would come and go with each thought, and move the dots.
        let latest = thinking.text.lines().rev().map(str::trim).find(|line| !line.is_empty());
        let latest = latest.filter(|_| !row.is_open()).map(str::to_owned);
        row.working(line("Thinking".into()), cx)
            .child(verb("Thinking", look.foreground))
            .children(latest.map(|latest| div().min_w_0().truncate().text_color(look.faint).child(latest)))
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
    let under = row.is_open().then(|| {
        let text = row
            .body
            .keep_grown("text", cx, |before, _| Lines::grown(before, thinking.text.trim().to_owned()));
        let under = div().pl(LABEL_COLUMN).pr_10().pb_2().text_size(STEP).line_height(STEP_LINE);
        under.text_color(look.muted).child(text.view(row.body.id("text")))
    });
    v_flex().w_full().child(row.line(line)).children(under).into_any_element()
}
