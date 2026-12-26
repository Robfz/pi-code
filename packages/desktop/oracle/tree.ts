/**
 * Prints, as JSON, the rows that the web client's session tree has for the recorded fixtures and for `TREES`
 * random sessions, some with collapsed branches: `{ transcript, collapsed, shown }[]`. Labels are left out of what
 * is shown, as the desktop client has none. `tests/oracle.rs` compares.
 */
import "./web.ts";
import { applyServerEventToCaches, type SessionCaches } from "../../protocol/src/caches.ts";
import { formatFileBlock } from "../../protocol/src/file-blocks.ts";
import {
  fixtureNames,
  fixtureToServerEvents,
  loadFixture,
} from "../../protocol/src/testing/fixture-events.ts";
import { formatPrBlock } from "../../protocol/src/testing/pr-blocks.ts";
import type { SessionEntry } from "../../protocol/src/types.ts";

const { buildTreeModel, flattenTree } = await import("../../web/src/features/tree/tree-model.ts");

// The same numbers every time.
let state = 11;
const random = (below: number) => {
  state = (state * 48271) % 2147483647;
  return state % below;
};
const chance = (percent: number) => random(100) < percent;
const pick = <T>(items: readonly T[]) => items[random(items.length)] as T;

/** Rust has no halves of characters: where the web cuts one in two, the desktop client leaves it out. */
const whole = (text: string) => text.replace(/\s*\p{Cs}…$/u, "…");

function show(entries: SessionEntry[], leafId: string | null, collapsed: string[]) {
  const model = buildTreeModel(entries, leafId);
  return {
    current: model.currentId,
    rows: flattenTree(model, new Set(collapsed)).map((row) => ({
      id: row.item.id,
      kind: row.item.kind,
      text: whole(row.item.text),
      depth: row.depth,
      children: row.item.children.length,
      lines: row.guides,
      elbow: row.elbow,
      linkUp: row.linkUp,
      onPath: model.activePath.has(row.item.id),
    })),
  };
}

const makeCase = (entries: SessionEntry[], leafId: string | null, collapsed: string[]) => ({
  transcript: { entries, leafId },
  collapsed,
  shown: show(entries, leafId, collapsed),
});

function recorded(name: string) {
  let caches = {
    agent: { id: "a" },
    state: null,
    transcript: { entries: [], leafId: null },
    stats: null,
  } as unknown as SessionCaches;
  for (const event of fixtureToServerEvents(loadFixture(name))) {
    caches = applyServerEventToCaches(caches, event);
  }
  return makeCase(caches.transcript.entries, caches.transcript.leafId, []);
}

const SPACES = [" ", "  ", "\n", "\t", "\r\n\n", "\u00a0", "\ufeff", "\u0085"];
const WORDS = ["a", "word", "año", "日本", "😀", "👩‍💻", "\u202e", "</file>", "x".repeat(70)];

function words(): string {
  const count = pick([0, 1, 3, 20, 200]);
  return Array.from({ length: count }, () => pick(WORDS) + pick(SPACES)).join("");
}

function typed(): string {
  const blocks = [];
  if (chance(10)) {
    const args = words().trim();
    const skill = '<skill name="review" location="/s/SKILL.md">\nSteps\n</skill>';
    return args === "" ? skill : `${skill}\n\n${args}`;
  }
  while (chance(20))
    blocks.push(formatFileBlock({ name: pick(["a.ts", "/w/b.md", "docs/", "/"]), text: words() }));
  if (chance(10)) {
    const state = "open" as const;
    const pr = { number: 12, title: `Speed ${words()}`, state, url: "u", text: "context" };
    blocks.push(formatPrBlock({ ...pr, update: chance(50) }));
  }
  return blocks.join("") + words();
}

function body(): Record<string, unknown> {
  const text = () => ({ type: "text", text: words() });
  const kind = random(12);
  if (kind < 4) {
    const content = chance(50) ? typed() : [{ type: "text", text: typed() }, text()];
    return { type: "message", message: { role: "user", content } };
  }
  if (kind < 8) {
    const call = { type: "toolCall", id: "t", name: "read", arguments: {} };
    const content = [text(), text(), call].filter(() => chance(50));
    const ending = pick([
      { stopReason: "stop" },
      { stopReason: "aborted" },
      { stopReason: "error", errorMessage: `Overloaded ${words()}` },
      { stopReason: "error", errorMessage: "" },
    ]);
    return { type: "message", message: { role: "assistant", content, ...ending } };
  }
  if (kind === 8) {
    const result = { role: "toolResult", toolCallId: "t", toolName: "read", content: [text()] };
    return { type: "message", message: result };
  }
  if (kind === 9) {
    const tokensBefore = pick([0, 999, 1234, 48_000, 1_240_000]);
    return { type: "compaction", summary: words(), firstKeptEntryId: "e0", tokensBefore };
  }
  if (kind === 10) return { type: "branch_summary", fromId: "e0", summary: words() };
  return pick([
    { type: "label", targetId: "e0", label: "checkpoint" },
    { type: "model_change", provider: "p", modelId: "m" },
    { type: "custom", customType: "note", data: {} },
  ]);
}

function tree() {
  const count = pick([0, 1, 5, 20, 60]);
  // How often an entry goes on from the one before it.
  const straight = pick([20, 70, 95]);
  const entries = Array.from({ length: count }, (_, ix) => {
    const before = chance(straight) ? ix - 1 : random(ix + 1) - 1;
    const parentId = before < 0 ? null : chance(2) ? "gone" : `e${before}`;
    return { id: `e${ix}`, parentId, timestamp: "", ...body() } as unknown as SessionEntry;
  });
  const leafId = count === 0 || chance(5) ? null : `e${chance(50) ? count - 1 : random(count)}`;
  const collapsed = entries.filter(() => chance(pick([0, 15]))).map(({ id }) => id);
  return makeCase(entries, leafId, collapsed);
}

const trees = Array.from({ length: Number(process.env.TREES ?? 400) }, tree);
process.stdout.write(JSON.stringify([...fixtureNames().map(recorded), ...trees]));
