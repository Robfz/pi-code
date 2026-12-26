/** Session files as pi writes them, for conversations of mini-pi (`dev/harness.ts`), which goes on with them. */
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname } from "node:path";

/** An entry: its id, the entry it follows, and what it is. */
type Entry = [id: string, parentId: string | null, body: Record<string, unknown>];

const user = (text: string) => ({
  type: "message",
  message: { role: "user", content: [{ type: "text", text }] },
});
const assistant = (text: string, call?: { id: string; command: string }) => ({
  type: "message",
  message: {
    role: "assistant",
    content: [
      { type: "text", text },
      ...(call
        ? [{ type: "toolCall", id: call.id, name: "bash", arguments: { command: call.command } }]
        : []),
    ],
    stopReason: call ? "toolUse" : "stop",
  },
});
const result = (toolCallId: string, text: string) => ({
  type: "message",
  message: {
    role: "toolResult",
    toolCallId,
    toolName: "bash",
    content: [{ type: "text", text }],
    isError: false,
  },
});

/** A question and its answer. */
export const chat = (prompt: string): Entry[] => [
  ["s0000001", null, user(prompt)],
  ["s0000002", "s0000001", assistant(`An answer to: ${prompt}`)],
];

/**
 * A session with branches:
 *
 *     Plan the cache ─ A map … ┬ Make it a file ─ (ls) ─ A file … ─ Test it ─ Tested.
 *                              ├ [summary of it] ─ Keep it in memory ─ In memory … ┬ Bound its size ─ Bounded.
 *                              │                                                  └ Share it ─ Shared.
 *                              └ [compaction] ─ Measure it first ─ Measured …      (the leaf)
 */
export const TREE: Entry[] = [
  ["t0000001", null, user("Plan the cache")],
  ["t0000002", "t0000001", assistant("A map from paths to parsed files.")],
  ["t0000003", "t0000002", user("Make it a file")],
  ["t0000004", "t0000003", assistant("", { id: "ls", command: "ls" })],
  ["t0000005", "t0000004", result("ls", "README.md\nsrc")],
  ["t0000006", "t0000005", assistant("A file per project, read at the start.")],
  ["t0000007", "t0000006", user("Test it")],
  ["t0000008", "t0000007", assistant("Tested.")],
  [
    "t0000009",
    "t0000002",
    {
      type: "branch_summary",
      fromId: "t0000008",
      summary: "A file per project was tried and tested.",
    },
  ],
  ["t0000010", "t0000009", user("Keep it in memory")],
  ["t0000011", "t0000010", assistant("In memory, without a file.")],
  ["t0000012", "t0000011", user("Bound its size")],
  ["t0000013", "t0000012", assistant("Bounded.")],
  ["t0000014", "t0000011", user("Share it")],
  ["t0000015", "t0000014", assistant("Shared.")],
  [
    "t0000016",
    "t0000002",
    {
      type: "compaction",
      summary: "The cache maps paths to parsed files.",
      firstKeptEntryId: "t0000002",
      tokensBefore: 48_000,
    },
  ],
  ["t0000017", "t0000016", user("Measure it first")],
  ["t0000018", "t0000017", assistant("Measured: parsing takes 40 ms.")],
];

/** Writes the session, whose entries end at `at`, a second apart. */
export function writeSession(
  file: string,
  { id, cwd, at }: { id: string; cwd: string; at: Date },
  entries: Entry[],
): void {
  const start = at.getTime() - entries.length * 1000;
  const time = (ix: number) => start + ix * 1000;
  const iso = (ix: number) => new Date(time(ix)).toISOString();
  const records = [
    { type: "session", version: 3, id, timestamp: iso(0), cwd },
    ...entries.map(([entryId, parentId, body], ix) => ({
      ...body,
      ...("message" in body && {
        message: { ...(body.message as object), timestamp: time(ix + 1) },
      }),
      id: entryId,
      parentId,
      timestamp: iso(ix + 1),
    })),
  ];
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, `${records.map((record) => JSON.stringify(record)).join("\n")}\n`);
}
