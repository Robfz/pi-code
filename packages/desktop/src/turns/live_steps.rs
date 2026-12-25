//! What the live turn adds to its committed steps: a port of `transcript/live-steps.ts`.

use std::sync::Arc;

use super::{Step, StepKind, Thinking, ToolStep, Turns, block_key};
use crate::live::{LiveState, StreamingBlock, StreamingMessage, ToolRun};

/// Whether the last turn is live: it shows what is in flight, and isn't finished.
pub fn is_live(live: &LiveState) -> bool {
    live.run.active || live.streaming.is_some() || live.pending_user.is_some()
}

impl Step {
    /// A call as its run has it.
    pub(super) fn from_run(id: &str, run: &ToolRun) -> Self {
        let args = run.args.clone().unwrap_or_default();
        let call = ToolStep { name: run.tool_name.as_str().into(), args, args_text: None };
        Self { key: id.into(), kind: StepKind::Tool(call) }
    }
}

/// The step of a block of the assistant message in flight. None while there is nothing to show of it.
pub(super) fn streaming_step(message: &StreamingMessage, index: u32, block: &StreamingBlock) -> Option<Step> {
    let key = block_key(message.timestamp, index);
    Some(match block {
        StreamingBlock::Text { text, .. } if text.trim().is_empty() => return None,
        StreamingBlock::Thinking { text, done: true, .. } if text.trim().is_empty() => return None,
        StreamingBlock::Text { text, done, .. } => {
            Step { key, kind: StepKind::Text { text: text.as_str().into(), streaming: !done } }
        }
        StreamingBlock::Thinking { text, done, started_at, ended_at } => {
            let duration_ms = started_at.zip(*ended_at).map(|(start, end)| end - start);
            let text = text.as_str().into();
            let thinking = Thinking { text, redacted: false, live: !done, duration_ms };
            Step { key, kind: StepKind::Thinking(thinking) }
        }
        StreamingBlock::ToolCall { id, name, args_text, call, .. } => {
            let key = if id.is_empty() { format!("pending-{index}").into() } else { id.as_str().into() };
            let args = call.as_ref().map(|call| call.arguments.clone()).unwrap_or_default();
            let args_text = call.is_none().then(|| Arc::from(args_text.as_str()));
            Step { key, kind: StepKind::Tool(ToolStep { name: name.as_str().into(), args, args_text }) }
        }
    })
}

/// The streaming message's blocks, then the running tools whose call is neither committed nor
/// streaming, as after a reload. An entry can be committed in the same update that clears its live
/// state, or before: its steps aren't repeated.
pub fn live_steps(live: &LiveState, turns: &Turns) -> Vec<Step> {
    let committed = turns.last().map_or(&[][..], |turn| &turn.steps);
    let streamed = live.streaming.iter().flat_map(|message| {
        message.blocks.iter().filter_map(|(index, block)| streaming_step(message, *index, block))
    });
    let mut steps: Vec<Step> = streamed.collect();
    let streaming = steps.len();
    for (id, run) in &live.tools {
        if turns.turn_of(id).is_none() && !steps[..streaming].iter().any(|step| *step.key == **id) {
            steps.push(Step::from_run(id, run));
        }
    }
    steps.retain(|step| !committed.iter().any(|committed| committed.key == step.key));
    steps
}
