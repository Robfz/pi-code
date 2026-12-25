//! Whether a tool call runs, and what the agent is doing: a port of `store/tool-status.ts`. Rows and
//! the live status go by this alone, so they agree.

use super::{Step, StepKind, Turns, live_steps::streaming_step};
use crate::live::{LiveState, Retry, StreamingBlock, ToolStatus};
use crate::protocol::ToolResult;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CallStatus {
    /// The assistant streams its arguments.
    Streaming,
    /// Its arguments are complete: it waits for its execution or runs.
    Running,
    Done,
    Failed,
}

impl CallStatus {
    pub fn is_active(self) -> bool {
        matches!(self, Self::Streaming | Self::Running)
    }
}

impl Turns {
    /// The committed result says, else the live run, else whether the arguments stream. A call with
    /// none of these runs if it is in the live turn; one in an earlier turn, left unanswered by an
    /// aborted message, is done.
    pub fn status(&self, live: &LiveState, call: &str, streaming: bool) -> CallStatus {
        if let Some(ToolResult { is_error, .. }) = self.result(call) {
            return if *is_error { CallStatus::Failed } else { CallStatus::Done };
        }
        match live.tools.get(call).map(|run| run.status) {
            Some(ToolStatus::Running) => CallStatus::Running,
            Some(ToolStatus::Done) => CallStatus::Done,
            Some(ToolStatus::Error) => CallStatus::Failed,
            None if streaming => CallStatus::Streaming,
            None if live.run.active && self.is_in_live_turn(live, call) => CallStatus::Running,
            None => CallStatus::Done,
        }
    }

    /// The live turn is the branch's last with the streaming message; a pending user message starts
    /// another, which has only the streaming message.
    fn is_in_live_turn(&self, live: &LiveState, call: &str) -> bool {
        self.turn_of(call).is_none_or(|turn| turn + 1 == self.len() && live.pending_user.is_none())
    }

    pub fn step_status(&self, live: &LiveState, step: &Step) -> CallStatus {
        let streaming = matches!(&step.kind, StepKind::Tool(call) if call.args_text.is_some());
        self.status(live, &step.key, streaming)
    }

    /// The first call whose row says that it runs.
    fn active_call(&self, live: &LiveState) -> Option<Step> {
        let running =
            |step: &Step| matches!(step.kind, StepKind::Tool(_)) && self.step_status(live, step).is_active();
        let runs = live.tools.iter().map(|(id, run)| Step::from_run(id, run));
        // The message can be long: its texts aren't copied for this.
        let is_call = |block: &&StreamingBlock| matches!(block, StreamingBlock::ToolCall { .. });
        runs.into_iter()
            .find(running)
            .or_else(|| self.last()?.steps.iter().find(|step| running(step)).cloned())
            .or_else(|| {
                let message = live.streaming.as_ref()?;
                let calls = message.blocks.iter().filter(|(_, block)| is_call(block));
                calls.filter_map(|(index, block)| streaming_step(message, *index, block)).find(running)
            })
    }

    /// What the agent is doing. None unless a run is active or a compaction or retry is pending.
    pub fn activity<'a>(&self, live: &'a LiveState) -> Option<Activity<'a>> {
        let run = &live.run;
        if !run.active && run.compaction.is_none() && run.retry.is_none() {
            return None;
        }
        let is_live_thinking = |block| matches!(block, &StreamingBlock::Thinking { done: false, .. });
        let thinking = live.streaming.iter().any(|message| message.blocks.values().any(is_live_thinking));
        let call = self.active_call(live);
        let shown_by_row = thinking || call.is_some();
        let kind = match (&run.compaction, &run.retry, call) {
            (Some(_), ..) => ActivityKind::Compacting,
            (None, Some(retry), _) => ActivityKind::Retrying(retry),
            _ if thinking => ActivityKind::Thinking,
            (.., Some(call)) => ActivityKind::Tool(call),
            _ => ActivityKind::Working,
        };
        Some(Activity { kind, shown_by_row })
    }
}

#[derive(Debug)]
pub struct Activity<'a> {
    pub kind: ActivityKind<'a>,
    /// A row of the transcript shows that the agent is at work: a running call's, or live thinking's.
    pub shown_by_row: bool,
}

#[derive(Debug)]
pub enum ActivityKind<'a> {
    Compacting,
    Retrying(&'a Retry),
    Thinking,
    /// The first call that runs.
    Tool(Step),
    Working,
}
