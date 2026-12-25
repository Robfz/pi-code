//! The last line of the live turn, while no row above says that the agent is at work: what it is doing,
//! and for how long.

use gpui_kit::component::h_flex;
use gpui_kit::*;
use pi_code_client::turns::ActivityKind;

use super::RowContext;
use crate::tools::running_phrase;
use crate::views::StepLine;
use crate::views::clock::{countdown, elapsed, seconds_left};
use crate::views::look::{ICON, Look, META};

fn phrase(activity: &ActivityKind) -> SharedString {
    match activity {
        ActivityKind::Compacting => "Compacting context".into(),
        ActivityKind::Retrying(retry) => {
            format!("Retrying {}/{} · {}", retry.attempt, retry.max_attempts, retry.error_message).into()
        }
        ActivityKind::Thinking => "Thinking".into(),
        ActivityKind::Tool(call) => running_phrase(call),
        ActivityKind::Working => "Working".into(),
    }
}

pub fn render(row: &RowContext, cx: &App) -> AnyElement {
    let look = Look::of(cx);
    let conversation = row.store.read(cx).conversation.as_ref();
    let Some((conversation, session)) = conversation.and_then(|c| Some((c, c.session.as_ref()?))) else {
        return div().into_any_element();
    };
    let run = &session.live.run;
    let activity = conversation.turns().activity(&session.live);
    let phrase = activity.map(|activity| phrase(&activity.kind)).unwrap_or_default();
    let retry_at = run.retry.as_ref().map(|retry| retry.started_at + retry.delay_ms);
    let retry_at = retry_at.filter(|at| seconds_left(*at) > 0);
    // The chevron's place stays empty, so the time ends where those of the rows do.
    let timer = run.started_at.map(|at| {
        h_flex()
            .flex_none()
            .ml_auto()
            .pr(ICON + px(8.))
            .text_size(META)
            .text_color(look.faint)
            .child(elapsed(at))
    });
    let line = StepLine::new(row.key.clone(), phrase.clone())
        .role(Role::Status)
        .child(div().min_w_0().truncate().text_color(look.foreground).child(phrase))
        .children(retry_at.map(|at| countdown(at, cx)))
        .children(timer);
    row.working(line, cx).into_any_element()
}

#[cfg(test)]
mod tests {
    use pi_code_client::live::LiveState;
    use pi_code_client::turns::Turns;
    use serde_json::{Value, json};

    fn phrase(live: Value) -> Option<String> {
        let live: LiveState = serde_json::from_value(live).unwrap();
        Some(super::phrase(&Turns::default().activity(&live)?.kind).to_string())
    }

    #[test]
    fn says_what_the_agent_is_doing() {
        let retry = json!({ "attempt": 2, "maxAttempts": 3, "delayMs": 0, "errorMessage": "overloaded", "startedAt": 0 });
        let is = |live: Value, expected: &str| assert_eq!(phrase(live).as_deref(), Some(expected));
        is(json!({ "run": { "compaction": { "reason": "manual" }, "retry": retry } }), "Compacting context");
        is(json!({ "run": { "active": true, "retry": retry } }), "Retrying 2/3 · overloaded");
        let block = json!({ "0": { "type": "thinking", "text": "Hm", "done": false } });
        is(json!({ "run": { "active": true }, "streaming": { "blocks": block } }), "Thinking");
        let tool = |name: &str, args: Value| {
            json!({ "run": { "active": true },
            "tools": { "t1": { "toolName": name, "args": args, "status": "running" } } })
        };
        is(tool("read", json!({ "path": "src/foo.ts" })), "Reading foo.ts");
        is(tool("bash", json!({ "command": "cd /x && pnpm test" })), "Running pnpm test");
        is(json!({ "run": { "active": true } }), "Working");
        assert_eq!(phrase(json!({})), None);
    }
}
