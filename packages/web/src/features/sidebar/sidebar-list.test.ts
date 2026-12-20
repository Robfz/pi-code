import type { RepoLayout, SessionSummary } from "@pi-code/protocol";
import { describe, expect, it } from "vitest";
import type { InboxFilter } from "@/features/catalog/inbox-filter";
import { agentStatus } from "@/lib/agent-status";
import { makeAgent } from "@/test/fixtures";
import { buildSidebarList, nestsCheckouts, type SidebarListGroup } from "./sidebar-list";
import { buildSidebarGroups, type SidebarRow } from "./sidebar-model";

function session(patch: Partial<SessionSummary> & { file: string }): SessionSummary {
  return {
    id: patch.file,
    cwd: "/home/me/alpha",
    createdAt: "2026-01-01T00:00:00.000Z",
    updatedAt: "2026-01-01T00:00:00.000Z",
    ...patch,
  };
}

const at = (day: number) => `2026-01-${String(day).padStart(2, "0")}T00:00:00.000Z`;

const R = "/home/me/pi-code";
const layout = (role: RepoLayout["role"]): RepoLayout => ({
  repo: R,
  role,
  main: `${R}/main`,
  worktrees: R,
});

/** A pinned repo with a main checkout and two linked worktrees, and two plain folders. */
const groups = buildSidebarGroups({
  agents: [
    makeAgent({
      id: "ask",
      cwd: "/home/me/alpha",
      sessionName: "Ask me",
      attention: "input",
      startedAt: at(9),
    }),
    makeAgent({
      id: "run",
      cwd: `${R}/main`,
      sessionName: "Run it",
      isStreaming: true,
      layout: layout("main"),
      startedAt: at(3),
    }),
    makeAgent({
      id: "done",
      cwd: "/home/me/beta",
      sessionName: "Done deal",
      attention: "finished",
      status: "exited",
    }),
    makeAgent({
      id: "fail",
      cwd: `${R}/wt`,
      sessionName: "Broken build",
      attention: "failed",
      layout: layout("worktree"),
      startedAt: at(8),
    }),
    makeAgent({ id: "idle", cwd: "/home/me/beta", sessionName: "Idle chat", startedAt: at(5) }),
  ],
  sessions: [
    session({ file: "old", lastPromptAt: at(1), name: "Old login notes" }),
    session({
      file: "spare",
      cwd: `${R}/spare`,
      lastPromptAt: at(2),
      name: "Spare parts",
      layout: layout("worktree"),
    }),
  ],
  pinned: [R],
});

const statusOf = (row: SidebarRow) => agentStatus(row.agent);
const list = (filter: InboxFilter = "all", query = "") =>
  buildSidebarList(groups, { filter, query, statusOf });
/** Each group's rows by key, a repo's per folder (its container, then each checkout). */
const shape = (shown: SidebarListGroup[]) =>
  shown.map(({ group, items, worktrees }) =>
    group.kind === "folder"
      ? [group.label, items.map((item) => item.row.key)]
      : [
          group.label,
          items.map((item) => item.row.key),
          worktrees.map((w) => [w.worktree.label, w.items.map((item) => item.row.key)]),
        ],
  );

describe("buildSidebarList", () => {
  it("lists each row once: Needs you, else Active for a live agent, else its group", () => {
    const { needs, active, groups: shown } = list();
    expect(needs.map((item) => [item.row.key, item.status, item.folder])).toEqual([
      ["ask", "input", "alpha"],
      ["fail", "failed", "pi-code"],
    ]);
    // Live agents across groups, most recent first.
    expect(active.map((item) => [item.row.key, item.status, item.folder])).toEqual([
      ["idle", "idle", "beta"],
      ["run", "working", "pi-code"],
    ]);
    // The repo keeps every checkout, even one left without rows; the folders their other rows.
    expect(shape(shown)).toEqual([
      [
        "pi-code",
        [],
        [
          ["main", []],
          ["spare", ["spare"]],
          ["wt", []],
        ],
      ],
      ["alpha", ["old"]],
      ["beta", ["done"]],
    ]);
  });

  it("keeps a plain folder whose rows are all listed elsewhere, dropping it while filtering", () => {
    const solo = buildSidebarGroups({
      agents: [
        makeAgent({ id: "ask", cwd: "/home/me/solo", attention: "input" }),
        makeAgent({ id: "busy", cwd: "/home/me/solo", isStreaming: true }),
      ],
      sessions: [],
    });
    const all = buildSidebarList(solo, { filter: "all", query: "", statusOf });
    expect(all.needs.map((item) => item.row.key)).toEqual(["ask"]);
    expect(all.active.map((item) => item.row.key)).toEqual(["busy"]);
    expect(shape(all.groups)).toEqual([["solo", []]]);
    const working = buildSidebarList(solo, { filter: "working", query: "", statusOf });
    expect(working.active.map((item) => item.row.key)).toEqual(["busy"]);
    expect(working.groups).toEqual([]);
  });

  it("counts each filter's rows as the inbox tiles do", () => {
    expect(list().counts).toEqual({ all: 7, working: 1, input: 2, done: 1 });
  });

  it("keeps one filter's rows, dropping what shows none", () => {
    expect(list("working").groups).toEqual([]);
    expect(list("working").needs).toEqual([]);
    expect(list("working").active.map((item) => item.row.key)).toEqual(["run"]);
    expect(shape(list("done").groups)).toEqual([["beta", ["done"]]]);
    expect(list("input").groups).toEqual([]);
    expect(list("input").needs.map((item) => item.row.key)).toEqual(["ask", "fail"]);
    expect(list("input").active).toEqual([]);
    // Counts stay those of every row.
    expect(list("done").counts).toEqual(list().counts);
  });

  it("searches titles, counting only what the search keeps", () => {
    const found = list("all", "o");
    expect(found.needs.map((item) => item.row.key)).toEqual(["fail"]);
    expect(found.active).toEqual([]);
    expect(shape(found.groups)).toEqual([
      ["alpha", ["old"]],
      ["beta", ["done"]],
    ]);
    expect(found.counts).toEqual({ all: 3, working: 0, input: 1, done: 1 });
    expect(shape(list("all", "  LOGIN ").groups)).toEqual([["alpha", ["old"]]]);
    expect(list("all", "idle").active.map((item) => item.row.key)).toEqual(["idle"]);
    expect(list("all", "idle").groups).toEqual([]);
    expect(list("all", "nothing like it").groups).toEqual([]);
  });

  it("says whether a filter or search applies", () => {
    expect(list().filtering).toBe(false);
    expect(list("all", "   ").filtering).toBe(false);
    expect(list("all", "o").filtering).toBe(true);
    expect(list("done").filtering).toBe(true);
  });

  it("gives each shown row its status and keeps the overview's group unfiltered", () => {
    const [beta] = list("done").groups;
    expect(beta?.items).toEqual([
      { row: expect.objectContaining({ key: "done" }), status: "finished" },
    ]);
    expect(beta?.group).toBe(groups.find((group) => group.label === "beta"));
  });
});

describe("nestsCheckouts", () => {
  it("nests a repo with linked worktrees or container rows, not one with only its main", () => {
    const repo = groups[0];
    if (repo?.kind !== "repo") throw new Error("no repo");
    expect(nestsCheckouts(repo)).toBe(true);
    const main = repo.worktrees.filter((w) => w.role === "main");
    expect(nestsCheckouts({ ...repo, worktrees: main })).toBe(false);
    expect(nestsCheckouts({ ...repo, worktrees: main, items: main[0]?.items ?? [] })).toBe(true);
  });
});
