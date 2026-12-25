/**
 * Prints a recording of a long `spawn` run, to measure the client with:
 *
 *   node dev/spawn-load.ts parallel|ultraspawn [<agents>] > /tmp/load.jsonl
 *   node dev/harness.ts /tmp/load.jsonl@1
 *
 * For a minute, six updates a second. In parallel, each of 16 agents makes 50 calls and answers at
 * some length, and every update has all that they read, as pi sends it: up to 1 MB. An ultraspawn has
 * 30 agents and logs a line with every other update.
 */
const [mode = "parallel", count = mode === "parallel" ? "16" : "30"] = process.argv.slice(2);
const AGENTS = Number(count);
const UPDATES = 360;
const EVERY_MS = 167;
const CALLS = 50;

let t = 0;
const line = (dir: "in" | "out", line: object, after = 1) => {
  t += after;
  console.log(JSON.stringify({ t, dir, line }));
};
let queries = 0;
const query = (command: { type: string; since?: string }, data: object) => {
  const id = `q${++queries}`;
  line("in", { id, ...command });
  line("out", { id, type: "response", command: command.type, success: true, data });
};
const text = (text: string) => ({ type: "text", text });
const usage = (cost: number, turns: number) => ({
  input: 1200 * turns,
  output: 90 * turns,
  cacheRead: 0,
  cacheWrite: 0,
  cost,
  contextTokens: 1300 * turns,
  turns,
});

const START = 1790000000000;
let last: string | null = null;
let entries = 0;
/** A message as pi says it, and the entry the server then asks for. */
const message = (message: object) => {
  const timestamp = START + t;
  const entry = {
    type: "message",
    id: `m${entries++}`,
    parentId: last,
    timestamp: new Date(timestamp).toISOString(),
    message: { ...message, timestamp },
  };
  line("out", { type: "message_start", message: entry.message });
  line("out", { type: "message_end", message: entry.message });
  const since = last ? { since: last } : {};
  last = entry.id;
  query({ type: "get_entries", ...since }, { entries: [entry], leafId: entry.id });
};

const answer = (agent: number) =>
  `## Module ${agent}\n\n${"What it does, and what it needs from the modules around it. ".repeat(6)}\n\n- One\n- Two\n\n`.repeat(
    4,
  );
const file = "const watered = beds.filter((bed) => bed.isDry);\n".repeat(20);

/** An agent's conversation after `calls` calls, the last still without its result, or all of it. */
const conversation = (agent: number, calls: number) => {
  const messages: object[] = [{ role: "user", content: [text(`Task: read module ${agent}`)] }];
  for (let call = 0; call < Math.min(calls, CALLS); call++) {
    const id = `a${agent}c${call}`;
    const args = { path: `src/module-${agent}/file-${call}.ts` };
    messages.push({
      role: "assistant",
      content: [{ type: "toolCall", id, name: "read", arguments: args }],
    });
    if (call < calls - 1) {
      messages.push({
        role: "toolResult",
        toolCallId: id,
        toolName: "read",
        content: [text(file)],
      });
    }
  }
  if (calls > CALLS) messages.push({ role: "assistant", content: [text(answer(agent))] });
  return messages;
};

const parallel = (update: number) => ({
  mode: "parallel",
  results: Array.from({ length: AGENTS }, (_, agent) => {
    const calls = Math.max(0, Math.floor((update / UPDATES) * (CALLS + 6)) - (agent % 5));
    const isDone = calls > CALLS;
    return {
      agent: "scout",
      agentSource: "project",
      task: `Read module ${agent}\n\nReport what it does.`,
      exitCode: 0,
      messages: conversation(agent, calls),
      stderr: "",
      usage: usage(calls * 0.0013, calls),
      model: "claude-haiku-4-5",
      ...(isDone && { durationMs: 50_000 + agent * 100, stopReason: "stop" }),
    };
  }),
});

const PER_AGENT = UPDATES / (AGENTS / 6 + 1);
const ultraspawn = (update: number) => {
  const agents = Array.from({ length: AGENTS }, (_, ix) => {
    const start = Math.floor(ix / 6) * PER_AGENT + (ix % 6) * 4;
    const end = start + PER_AGENT;
    const status = update < start ? "queued" : update < end ? "running" : "done";
    return {
      id: ix,
      agent: "reviewer",
      label: `module-${ix}`,
      phase: "review",
      phaseIndex: 0,
      status: status === "done" && ix % 9 === 4 ? "failed" : status,
      ...(ix % 9 === 4 && { reason: "timeout", error: "No answer within 60 s" }),
      ...(update >= start && { startedAt: `@${Math.round(start * EVERY_MS)}` }),
      ...(update >= end && { endedAt: `@${Math.round(end * EVERY_MS)}` }),
      attempts: update < start ? 0 : 1,
      cost: update < start ? 0 : Math.min(update - start, PER_AGENT) * 0.0007,
    };
  });
  const started = agents.filter((agent) => agent.status !== "queued");
  return {
    mode: "ultraspawn",
    name: "review",
    status: update < UPDATES ? "running" : "done",
    script: "return 1;",
    phases: [{ name: "review", status: update < UPDATES ? "running" : "done", startedAt: "@0" }],
    agents,
    spawned: started.length,
    logs: Array.from({ length: Math.floor(update / 2) }, (_, ix) => `module-${ix % AGENTS}: read`),
    results: started.map((agent) => ({ agent: agent.agent, usage: usage(agent.cost, 4) })),
    startedAt: "@0",
    ...(update >= UPDATES && { endedAt: `@${UPDATES * EVERY_MS}` }),
  };
};

const details = mode === "parallel" ? parallel : ultraspawn;
const args =
  mode === "parallel"
    ? { tasks: Array.from({ length: AGENTS }, () => ({ agent: "scout", task: "Read" })) }
    : { ultraspawn: "review" };
const spoken = (content: object[]) => ({ role: "assistant", content, stopReason: "stop" });

query({ type: "get_state" }, { sessionFile: "/tmp/load.jsonl", sessionId: "load" });
query({ type: "get_entries" }, { entries: [], leafId: null });
line("in", { id: "p1", type: "prompt", message: "Go" });
line("out", { id: "p1", type: "response", command: "prompt", success: true });
line("out", { type: "agent_start" });
message({ role: "user", content: [text("Go")] });
message(spoken([{ type: "toolCall", id: "s1", name: "spawn", arguments: args }]));
const call = { toolCallId: "s1", toolName: "spawn" };
line("out", { type: "tool_execution_start", ...call, args });
for (let update = 0; update < UPDATES; update++) {
  const partialResult = { content: [text("Running")], details: details(update) };
  line("out", { type: "tool_execution_update", ...call, args, partialResult }, EVERY_MS);
}
const result = { content: [text("All read.")], details: details(UPDATES) };
line("out", { type: "tool_execution_end", ...call, result, isError: false });
message({ role: "toolResult", ...call, ...result, isError: false });
message(spoken([text("All of them are read.")]));
line("out", { type: "agent_end", messages: [] });
line("out", { type: "agent_settled" });
