/**
 * Prints, for each recorded fixture, its server events and the state the TypeScript reducers reach
 * after every one, with the turns the web client makes of it, as JSON. `tests/oracle.rs` runs this and replays them.
 */
import { registerHooks } from "node:module";
import {
  activeBranch,
  applyServerEventToCaches,
  type SessionCaches,
} from "../../protocol/src/caches.ts";
import { initialLiveState, reduceLive } from "../../protocol/src/live.ts";
import {
  fixtureNames,
  fixtureToServerEvents,
  loadFixture,
} from "../../protocol/src/testing/fixture-events.ts";
import type { LiveState, ServerEvent } from "../../protocol/src/types.ts";

// The web client imports its own modules as `@/…` or without the extension, which its bundler
// resolves. Hooks aren't called here, so what they need of the component tree is left out.
const WEB = new URL("../../web/src/", import.meta.url).href;
registerHooks({
  resolve: (specifier, context, next) => {
    if (specifier === "@/store/context") {
      return next("data:text/javascript,export const useConversation = undefined;", context);
    }
    if (specifier.startsWith("@/")) return next(`${WEB}${specifier.slice(2)}.ts`, context);
    const extensionless = /^\.\.?\/[^.]*$/.test(specifier) && context.parentURL?.startsWith(WEB);
    return next(extensionless ? `${specifier}.ts` : specifier, context);
  },
});
const { selectSubagentSpend } = await import("../../web/src/store/selectors.ts");
const { selectTurns, turnStats } = await import("../../web/src/store/turns.ts");
const { selectLiveActivity, toolStatus } = await import("../../web/src/store/tool-status.ts");
const { failedToolCalls, foldSteps, groupCountLabel, groupSteps } = await import(
  "../../web/src/features/conversation/transcript/grouping.ts"
);
const { streamingSteps } = await import(
  "../../web/src/features/conversation/transcript/live-steps.ts"
);

type State = Parameters<typeof selectTurns>[0];
type Step = ReturnType<typeof selectTurns>[number]["steps"][number];

const keys = (steps: readonly Step[]) => steps.map((step) => step.key);

/** Rust reads the last digit of some numbers differently. */
const roundCost = <T extends { cost: number }>(stats: T): T => ({
  ...stats,
  cost: Number(stats.cost.toFixed(9)),
});

/** The transcript's turns, and what is in flight, as the web client makes them. */
function transcript(state: State) {
  const activity = selectLiveActivity(state);
  const step = (step: Step) => ({
    kind: step.kind,
    key: step.key,
    status:
      step.kind === "tool" ? toolStatus(state, step.toolCallId, step.streaming ?? false) : null,
  });
  return {
    turns: selectTurns(state).map((turn) => ({
      id: turn.id,
      user: turn.user !== undefined,
      steps: turn.steps.map(step),
      items: groupSteps(turn.steps, failedToolCalls(turn.entries)).map((item) =>
        item.kind === "group"
          ? { label: groupCountLabel(item.steps), keys: keys(item.steps) }
          : item.key,
      ),
      folded: keys(foldSteps(turn.steps).folded),
      stats: roundCost(turnStats(turn, "/")),
    })),
    streaming: streamingSteps(state.live.streaming).map(step),
    activity: activity
      ? {
          kind: activity.kind,
          // A call without an id yet has its place in the message for a key.
          call: activity.kind === "tool" ? activity.call.toolCallId || "pending" : null,
          shownByRow: activity.rowShimmers,
        }
      : null,
  };
}

const summary = (caches: SessionCaches, live: LiveState) => {
  const state = { ...caches, live } as unknown as State;
  return {
    live,
    stats: caches.stats,
    gitStatus: caches.gitStatus === undefined ? "unread" : caches.gitStatus,
    subagentSpend: selectSubagentSpend(state) ?? null,
    leafId: caches.transcript.leafId,
    entries: caches.transcript.entries.length,
    branch: activeBranch(caches.transcript).map((e) => e.id),
    sessionName: caches.agent.sessionName ?? null,
    isStreaming: caches.agent.isStreaming,
    thinkingLevel: caches.state?.thinkingLevel ?? null,
    transcript: transcript(state),
  };
};

function run(name: string, events: ServerEvent[]) {
  let live = initialLiveState();
  let caches: SessionCaches = {
    agent: {
      id: "a",
      cwd: "/",
      status: "ready",
      isStreaming: false,
      attention: "none",
      startedAt: "",
    },
    state: null,
    transcript: { entries: [], leafId: null },
    stats: null,
  };
  const steps = events.map((event) => {
    live = reduceLive(live, event);
    caches = applyServerEventToCaches(caches, event);
    return { event, after: summary(caches, live) };
  });
  return { name, steps };
}

const pi = (event: object, receivedAt = 1000) => ({ type: "pi", event, receivedAt });
const user = { role: "user", content: "hi", timestamp: 1 };
const start = pi({
  type: "message_start",
  message: { role: "assistant", content: [], timestamp: 5 },
});
const spawned = (...costs: number[]) => ({
  content: [],
  details: { mode: "parallel", results: [...costs.map((cost) => ({ usage: { cost } })), {}] },
});
const stats = (contextUsage?: object) => ({
  type: "stats",
  stats: {
    sessionFile: "/s.jsonl",
    sessionId: "s",
    userMessages: 1,
    assistantMessages: 2,
    toolCalls: 3,
    toolResults: 3,
    totalMessages: 6,
    tokens: { input: 1, output: 2, cacheRead: 3, cacheWrite: 4, total: 10 },
    cost: 0.25,
    ...(contextUsage && { contextUsage }),
  },
});
const update = (e: object, at?: number) =>
  pi({ type: "message_update", assistantMessageEvent: e }, at);
/**
 * Paths the recordings don't reach: retries, resets, exits, curators, tree moves, odd deltas, git
 * status, context usage, subagent costs.
 */
const synthetic = [
  pi({ type: "agent_start" }),
  pi({ type: "message_start", message: user }),
  pi({ type: "message_end", message: { ...user, content: "hi!" } }),
  start,
  update({ type: "text_delta", contentIndex: 0, delta: "no start" }, 1100),
  update({ type: "text_delta", contentIndex: 0, delta: "" }, 1150),
  update({ type: "thinking_start", contentIndex: 1 }, 1200),
  update({ type: "thinking_delta", contentIndex: 1, delta: "hm" }, 1300),
  update({ type: "thinking_end", contentIndex: 1, content: "hmm" }, 1450),
  update({ type: "toolcall_delta", contentIndex: 2, delta: '{"a"' }, 1500),
  update(
    {
      type: "toolcall_end",
      contentIndex: 3,
      toolCall: { type: "toolCall", id: "t1", name: "x", arguments: { a: 1 } },
    },
    1600,
  ),
  pi({
    type: "message_end",
    message: { role: "assistant", content: [], stopReason: "error", errorMessage: "boom" },
  }),
  pi(
    { type: "auto_retry_start", attempt: 1, maxAttempts: 3, delayMs: 2000, errorMessage: "boom" },
    1700,
  ),
  pi({ type: "auto_retry_end", success: false, finalError: "gave up" }),
  pi({ type: "tool_execution_start", toolCallId: "t1", toolName: "x", args: { a: 1 } }, 1800),
  { type: "curator", toolCallId: "t1", url: "http://c" },
  pi({
    type: "tool_execution_update",
    toolCallId: "t1",
    toolName: "x",
    args: { a: 2 },
    partialResult: { content: [] },
  }),
  pi(
    { type: "tool_execution_end", toolCallId: "t1", toolName: "x", result: null, isError: true },
    1950,
  ),
  pi(
    {
      type: "tool_execution_end",
      toolCallId: "t9",
      toolName: "y",
      result: { content: [] },
      isError: false,
    },
    1950,
  ),
  pi({ type: "queue_update", steering: ["s"], followUp: ["f"] }),
  pi({ type: "compaction_start", reason: "threshold" }),
  pi({ type: "compaction_end", errorMessage: "nope", aborted: false, willRetry: false }),
  { type: "bash_output", id: "b", delta: "one", command: "ls", excludeFromContext: true },
  { type: "bash_done", id: "b", result: { exitCode: 0 } },
  pi({ type: "agent_settled" }),
  {
    type: "entries_appended",
    leafId: "u",
    entries: [{ type: "message", id: "u", parentId: null, timestamp: "", message: user }],
  },
  { type: "entries_appended", leafId: null, entries: [] },
  start,
  {
    type: "agent_status",
    agent: {
      id: "a",
      cwd: "/",
      status: "exited",
      isStreaming: false,
      attention: "none",
      startedAt: "",
    },
  },
  pi({ type: "agent_start" }),
  start,
  pi({
    type: "message_end",
    message: {
      role: "assistant",
      content: [],
      stopReason: "error",
      errorMessage: "This operation was aborted",
    },
  }),
  pi({ type: "tool_execution_start", toolCallId: "t2", toolName: "x", args: null }),
  stats(),
  stats({ tokens: 500, contextWindow: 1000, percent: 50 }),
  stats({ tokens: null, contextWindow: 1000, percent: null }),
  { type: "git_status", status: { branch: "main", dirty: true } },
  { type: "git_status", status: { branch: null, dirty: false } },
  { type: "git_status", status: null },
  pi({ type: "tool_execution_start", toolCallId: "t3", toolName: "spawn", args: {} }),
  pi({
    type: "tool_execution_update",
    toolCallId: "t3",
    toolName: "spawn",
    args: {},
    partialResult: spawned(0.1),
  }),
  pi({
    type: "tool_execution_end",
    toolCallId: "t3",
    toolName: "spawn",
    result: spawned(0.1, 0.2),
    isError: false,
  }),
  {
    type: "entries_appended",
    leafId: "r",
    entries: [
      {
        type: "message",
        id: "r",
        parentId: null,
        timestamp: "",
        message: {
          role: "toolResult",
          toolCallId: "t3",
          toolName: "spawn",
          isError: false,
          ...spawned(0.1, 0.2),
        },
      },
    ],
  },
  pi({ type: "tool_execution_start", toolCallId: "t4", toolName: "spawn", args: {} }),
  pi({
    type: "tool_execution_end",
    toolCallId: "t4",
    toolName: "spawn",
    result: spawned(0.3),
    isError: false,
  }),
  { type: "transcript_reset", transcript: { entries: [], leafId: null }, state: {} },
  { type: "something_new", payload: 1 },
  { type: "live_reset" },
];

const cases = [
  ...fixtureNames().map((n) => run(n, fixtureToServerEvents(loadFixture(n)))),
  run("synthetic", synthetic as unknown as ServerEvent[]),
];
process.stdout.write(JSON.stringify(cases));
