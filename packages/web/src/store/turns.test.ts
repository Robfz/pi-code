import {
  activeBranch,
  type SessionEntry,
  type Transcript,
  type UserMessage,
} from "@pi-code/protocol";
import { describe, expect, it } from "vitest";
import { subagentCost } from "@/lib/subagent-details";
import { fixtureNames, fixtureTranscript, makeAgent } from "@/test/fixtures";
import { hydratedStore } from "@/test/render";
import { type Step, selectEmpty, selectTurns, type Turn, turnStats } from "./turns";

const turnsOf = (transcript: Transcript) => selectTurns(hydratedStore({ transcript }).getState());
const fixtureTurns = (name: string) => turnsOf(fixtureTranscript(name));
const userTurns = (turns: Turn[]) => turns.filter((t) => t.user !== undefined);
const kinds = (steps: Step[]) => steps.map((s) => s.kind);

/** A transcript from entries chained in order. */
function chain(messages: unknown[]): Transcript {
  const entries = messages.map((message, i) => ({
    type: "message",
    id: `e${i}`,
    parentId: i === 0 ? null : `e${i - 1}`,
    timestamp: new Date(0).toISOString(),
    message,
  })) as SessionEntry[];
  return { entries, leafId: entries.at(-1)?.id ?? null };
}

const user = (text: string, timestamp = 0) => ({ role: "user", content: text, timestamp });
const assistant = (content: unknown[], patch: Record<string, unknown> = {}) => ({
  role: "assistant",
  content,
  stopReason: "stop",
  usage: { cost: { total: 0.01 } },
  timestamp: 0,
  ...patch,
});
const text = (t: string) => ({ type: "text", text: t });
const call = (id: string, name: string, args: unknown) => ({
  type: "toolCall",
  id,
  name,
  arguments: args,
});
const result = (id: string, toolName: string, patch: Record<string, unknown> = {}) => ({
  role: "toolResult",
  toolCallId: id,
  toolName,
  content: [{ type: "text", text: "ok" }],
  isError: false,
  timestamp: 0,
  ...patch,
});

describe("selectTurns", () => {
  it("plain-answer: one user turn, after a leading turn of starting settings", () => {
    const turns = fixtureTurns("plain-answer");
    expect(userTurns(turns)).toHaveLength(1);
    expect(turns).toHaveLength(2);
    expect(turns[0]?.id).toBe("start");
    expect(turns[0]?.user).toBeUndefined();
    expect(turns[0]?.steps).toEqual([]); // the composer shows the starting settings
    expect(kinds(turns[1]?.steps ?? [])).toEqual(["thinking", "text"]);
  });

  it("a steer starts a new turn (steer-followup)", () => {
    const branch = activeBranch(fixtureTranscript("steer-followup"));
    const userIds = branch.flatMap((e) =>
      e.type === "message" && e.message.role === "user" ? [e.id] : [],
    );
    expect(userIds.length).toBeGreaterThan(2);
    const turns = userTurns(fixtureTurns("steer-followup"));
    expect(turns.map((t) => t.id)).toEqual(userIds);
    // The steered turn holds the tool call that was running when it arrived.
    expect(turns[0]?.steps.some((s) => s.kind === "tool")).toBe(true);
  });

  it("entries before the first user message form a turn without one (entry-types)", () => {
    const [first] = fixtureTurns("entry-types");
    expect(first?.id).toBe("start");
    expect(first?.user).toBeUndefined();
    expect(first?.entries.map((e) => e.type)).toEqual([
      "model_change",
      "thinking_level_change",
      "message", // the system message: in the turn, without a step
    ]);
    expect(first?.steps).toEqual([]);
  });

  it("keeps setting changes after the first user message", () => {
    const entry = (id: string, parentId: string | null, rest: Record<string, unknown>) =>
      ({ id, parentId, timestamp: new Date(0).toISOString(), ...rest }) as SessionEntry;
    const change = { type: "model_change", provider: "p", modelId: "m" };
    const entries = [
      entry("m0", null, change),
      entry("u1", "m0", { type: "message", message: user("hi") }),
      entry("m1", "u1", change),
    ];
    const [start, first] = turnsOf({ entries, leafId: "m1" });
    expect(start?.steps).toEqual([]);
    expect(first?.steps.map((s) => s.entryId)).toEqual(["m1"]);
  });

  it.each(fixtureNames())("puts every entry of %s in exactly one turn", (name) => {
    const transcript = fixtureTranscript(name);
    const branch = activeBranch(transcript);
    const seen = turnsOf(transcript).flatMap((t) => [
      ...(t.user ? [t.id] : []),
      ...t.entries.map((e) => e.id),
    ]);
    expect(seen).toEqual(branch.map((e) => e.id));
    // Steps come from the turn's own entries, in order.
    for (const turn of turnsOf(transcript)) {
      const ids = new Set(turn.entries.map((e) => e.id));
      for (const step of turn.steps) expect(ids.has(step.entryId as string)).toBe(true);
    }
  });

  it("shows stop notices as steps (abort)", () => {
    const [aborted, midTool] = userTurns(fixtureTurns("abort"));
    expect(kinds(aborted?.steps ?? []).at(-1)).toBe("stop");
    expect(kinds(midTool?.steps ?? [])).toEqual(["thinking", "tool", "stop"]);
  });

  it("is memoized on the active branch", () => {
    const store = hydratedStore({ transcript: fixtureTranscript("tool-calls") });
    expect(selectTurns(store.getState())).toBe(selectTurns(store.getState()));
  });

  it("keeps the identity of every turn a new entry doesn't land in", () => {
    const { entries, leafId } = chain([
      user("one"),
      assistant([text("first")]),
      user("two"),
      assistant([text("second")]),
    ]);
    const store = hydratedStore({ transcript: { entries, leafId } });
    const before = selectTurns(store.getState());
    const added = {
      type: "message",
      id: "e4",
      parentId: leafId,
      timestamp: new Date(0).toISOString(),
      message: assistant([text("more")]),
    } as SessionEntry;
    store.setState({ transcript: { entries: [...entries, added], leafId: "e4" } });
    const after = selectTurns(store.getState());
    expect(after).not.toBe(before);
    expect(after[0]).toBe(before[0]);
    expect(after[0]?.steps).toBe(before[0]?.steps);
    expect(after[1]).not.toBe(before[1]);
    expect(kinds(after[1]?.steps ?? [])).toEqual(["text", "text"]);
  });
});

describe("selectEmpty", () => {
  it("holds before the first user message, with only the starting settings", () => {
    expect(
      selectEmpty(hydratedStore({ transcript: fixtureTranscript("entry-types") }).getState()),
    ).toBe(false);
    const { entries } = fixtureTranscript("entry-types");
    const start = entries.slice(0, 3);
    expect(
      selectEmpty(
        hydratedStore({
          transcript: { entries: start, leafId: start.at(-1)?.id ?? null },
        }).getState(),
      ),
    ).toBe(true);
    expect(selectEmpty(hydratedStore().getState())).toBe(true);
  });

  it("ends once a message is pending or the agent has exited", () => {
    const pending = hydratedStore();
    pending.setState((s) => ({ live: { ...s.live, pendingUser: user("hi") as UserMessage } }));
    expect(selectEmpty(pending.getState())).toBe(false);
    expect(selectEmpty(hydratedStore({ agent: makeAgent({ status: "exited" }) }).getState())).toBe(
      false,
    );
  });
});

describe("turnStats", () => {
  it("final text: the text after the last tool or thinking step", () => {
    const [turn] = turnsOf(
      chain([
        user("go"),
        assistant([text("Let me look."), call("c1", "read", { path: "a" })]),
        result("c1", "read"),
        assistant([text("First part."), text("Second part.")]),
      ]),
    );
    expect(turnStats(turn as Turn).finalText).toBe("First part.\n\nSecond part.");
    const [plain] = userTurns(fixtureTurns("plain-answer"));
    expect(turnStats(plain as Turn).finalText).toBeTruthy();
  });

  it("no final text when the turn ends in a tool call", () => {
    const [turn] = turnsOf(
      chain([user("go"), assistant([text("Reading."), call("c1", "read", { path: "a" })])]),
    );
    expect(turnStats(turn as Turn).finalText).toBeUndefined();
  });

  it("duration: user message to the last assistant message's timestamp plus durationMs", () => {
    const messages = [
      user("go", 1_000),
      assistant([call("c1", "read", { path: "a" })], { timestamp: 2_000, durationMs: 300 }),
      result("c1", "read"),
      assistant([text("done")], { timestamp: 5_000, durationMs: 1_500 }),
    ];
    expect(turnStats(turnsOf(chain(messages))[0] as Turn).durationMs).toBe(5_500);
    // Legacy messages without durationMs end where the last one started.
    const legacy = messages.map((m) =>
      m.role === "assistant" ? { ...m, durationMs: undefined } : m,
    );
    expect(turnStats(turnsOf(chain(legacy))[0] as Turn).durationMs).toBe(4_000);
    // No duration without a user message.
    const [leading] = turnsOf(chain([assistant([text("hi")], { timestamp: 9 })]));
    expect(turnStats(leading as Turn).durationMs).toBeUndefined();
  });

  it("cost: assistant usage plus subagent spend (subagent)", () => {
    const [turn] = userTurns(fixtureTurns("subagent"));
    let assistants = 0;
    let spawn = 0;
    for (const entry of turn?.entries ?? []) {
      if (entry.type !== "message") continue;
      if (entry.message.role === "assistant") assistants += entry.message.usage.cost.total;
      if (entry.message.role === "toolResult") spawn += subagentCost(entry.message);
    }
    expect(spawn).toBeGreaterThan(0);
    expect(turnStats(turn as Turn).cost).toBeCloseTo(assistants + spawn, 10);
  });

  it("files: the edits of tool-calls", () => {
    const [turn] = userTurns(fixtureTurns("tool-calls"));
    expect(turnStats(turn as Turn).files).toMatchObject({ additions: 1, deletions: 1 });
  });

  it("files: distinct paths of successful edits and writes", () => {
    const patch = "@@ -1,2 +1,2 @@\n-a\n+b\n c\n";
    const [turn] = turnsOf(
      chain([
        user("go"),
        assistant([
          call("w1", "write", { path: "new.txt", content: "1\n2\n3\n" }),
          call("e1", "edit", { path: "new.txt" }),
          call("e2", "edit", { file_path: "other.txt" }),
          call("e3", "edit", { path: "failed.txt" }),
          call("r1", "read", { path: "read.txt" }),
        ]),
        result("w1", "write"),
        result("e1", "edit", { details: { patch } }),
        result("e2", "edit", { details: { patch } }),
        result("e3", "edit", { isError: true }),
        result("r1", "read"),
      ]),
    );
    expect(turnStats(turn as Turn).files).toEqual({
      additions: 5,
      deletions: 2,
      // In the order first changed; written then edited counts as edited.
      list: [
        { path: "new.txt", additions: 4, deletions: 1, written: false },
        { path: "other.txt", additions: 1, deletions: 1, written: false },
      ],
    });
    const [none] = userTurns(fixtureTurns("plain-answer"));
    expect(turnStats(none as Turn).files).toBeUndefined();
  });

  it("files: a file only written is marked written", () => {
    const [turn] = turnsOf(
      chain([
        user("go"),
        assistant([call("w1", "write", { path: "new.txt", content: "1\n2\n" })]),
        result("w1", "write"),
      ]),
    );
    expect(turnStats(turn as Turn).files?.list).toEqual([
      { path: "new.txt", additions: 2, deletions: 0, written: true },
    ]);
  });

  it("files: paths relative to the cwd, so an absolute and a relative path count once", () => {
    const patch = "@@ -1 +1 @@\n-a\n+b\n";
    const [turn] = turnsOf(
      chain([
        user("go"),
        assistant([
          call("e1", "edit", { path: "/repo/src/a.ts" }),
          call("e2", "edit", { path: "src/a.ts" }),
          call("e3", "edit", { path: "/elsewhere/b.ts" }),
        ]),
        result("e1", "edit", { details: { patch } }),
        result("e2", "edit", { details: { patch } }),
        result("e3", "edit", { details: { patch } }),
      ]),
    );
    expect(turnStats(turn as Turn, "/repo").files?.list).toEqual([
      { path: "src/a.ts", additions: 2, deletions: 2, written: false },
      { path: "/elsewhere/b.ts", additions: 1, deletions: 1, written: false },
    ]);
  });
});
