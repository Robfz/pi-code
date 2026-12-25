//! Consecutive exploration calls as one line, over their rows when it is open.

use gpui_kit::assets::IconName;
use gpui_kit::component::v_flex;
use gpui_kit::*;
use pi_code_client::turns::{Step, StepKind, group_count_label};

use super::{RowContext, tool};
use crate::tools::running_phrase;
use crate::views::StepLine;
use crate::views::look::Look;

pub fn render(row: &RowContext, steps: &[Step], cx: &App) -> AnyElement {
    let look = Look::of(cx);
    let conversation = row.store.read(cx).conversation.as_ref();
    let calls = steps.iter().filter(|step| matches!(step.kind, StepKind::Tool(_)));
    let running = conversation.zip(conversation.and_then(|c| c.session.as_ref()));
    let running = running.and_then(|(conversation, session)| {
        calls.clone().find(|step| conversation.turns().step_status(&session.live, step).is_active())
    });
    let verb = |color: Hsla| div().font_weight(FontWeight::MEDIUM).text_color(color);
    let line = if let Some(call) = running {
        let phrase = SharedString::from(format!("Exploring · {}", running_phrase(call)));
        row.working(StepLine::new(row.key.clone(), phrase.clone()), cx)
            .child(verb(look.foreground).min_w_0().truncate().child(phrase))
    } else {
        let counts = group_count_label(steps);
        StepLine::new(row.key.clone(), format!("Explored {counts}"))
            .icon(IconName::Compass)
            .child(verb(look.subtle).flex_none().child("Explored"))
            .child(div().min_w_0().truncate().child(counts))
    };
    // Those of an open group are under their own rows.
    let urls = conversation.filter(|_| !row.is_open()).and_then(|c| Some(&c.session.as_ref()?.live.curator));
    let urls = calls.filter_map(|step| urls?.get(&*step.key).map(|url| SharedString::from(url.clone())));
    let reviews = urls.filter_map(|url| tool::review(row, &url)).collect::<Vec<_>>();
    v_flex().w_full().child(row.line(line)).children(reviews).into_any_element()
}
