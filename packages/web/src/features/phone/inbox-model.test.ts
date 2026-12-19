import type { RepoLayout, SessionSummary } from "@pi-code/protocol";
import { describe, expect, it } from "vitest";
import { type InboxFilter, rowMeta, tileOf } from "@/features/catalog/inbox-filter";
import { buildSidebarGroups, type SidebarRow } from "@/features/sidebar/sidebar-model";
import { type AgentStatusKind, agentStatus } from "@/lib/agent-status";
import { makeAgent } from "@/test/fixtures";
import { buildInbox } from "./inbox-model";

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

/** A repo (pinned) with a main and a linked worktree, and two plain folders. */
const groups = buildSidebarGroups({
  agents: [
    makeAgent({ id: "ask", cwd: "/home/me/alpha", sessionFile: "f-ask", attention: "input" }),
    makeAgent({ id: "run", cwd: `${R}/main`, layout: layout("main"), isStreaming: true }),
    makeAgent({ id: "done", cwd: "/home/me/beta", sessionFile: "f-done", attention: "finished" }),
    makeAgent({ id: "fail", cwd: `${R}/wt`, layout: layout("worktree"), attention: "failed" }),
    makeAgent({ id: "idle", cwd: "/home/me/beta", sessionFile: "f-idle" }),
  ],
  sessions: [
    session({ file: "f-ask", lastPromptAt: at(5) }),
    session({ file: "f-done", cwd: "/home/me/beta", lastPromptAt: at(4) }),
    session({ file: "f-idle", cwd: "/home/me/beta", lastPromptAt: at(6) }),
    session({ file: "old", lastPromptAt: at(1), firstMessage: "Old one" }),
  ],
  pinned: [R],
});

const statusOf = (row: SidebarRow) => agentStatus(row.agent);
const inbox = (filter: InboxFilter = "all") =>
  buildInbox(groups, { pinned: [R], filter, statusOf });
const keys = (filter?: InboxFilter) =>
  inbox(filter).sections.map((section) => [
    section.kind,
    section.label,
    section.rows.map((item) => item.row.key),
  ]);

describe("tileOf", () => {
  it.each<[AgentStatusKind, string | undefined]>([
    ["working", "working"],
    ["input", "input"],
    ["failed", "input"],
    ["finished", "done"],
    ["idle", undefined],
    ["closed", undefined],
  ])("%s counts under %s", (status, tile) => {
    expect(tileOf(status)).toBe(tile);
  });
});

describe("buildInbox", () => {
  it("lists Needs you first, then the groups in the overview's order, pinned repos first", () => {
    expect(keys()).toEqual([
      ["needs", "Needs you", ["ask", "fail"]],
      ["pinned", "pi-code", ["run"]],
      ["group", "beta", ["idle", "done"]],
      ["group", "alpha", ["old"]],
    ]);
  });

  it("keeps a row needing the user only under Needs you, labelled with its group", () => {
    const needs = inbox().sections[0];
    expect(needs?.rows.map((item) => item.folder)).toEqual(["alpha", "pi-code"]);
    const elsewhere = inbox()
      .sections.slice(1)
      .flatMap((section) => section.rows);
    expect(elsewhere.some((item) => item.row.key === "ask" || item.row.key === "fail")).toBe(false);
  });

  it("counts every row's tile before filtering", () => {
    for (const filter of ["all", "working", "input", "done"] as const) {
      expect(inbox(filter).counts).toEqual({ all: 6, working: 1, input: 2, done: 1 });
    }
  });

  it("filters to one tile's rows, dropping sections left empty", () => {
    expect(keys("working")).toEqual([["pinned", "pi-code", ["run"]]]);
    expect(keys("input")).toEqual([["needs", "Needs you", ["ask", "fail"]]]);
    expect(keys("done")).toEqual([["group", "beta", ["done"]]]);
  });

  it("drops Needs you when nothing needs the user, and empty groups", () => {
    const quiet = buildSidebarGroups({
      agents: [makeAgent({ id: "a", cwd: "/home/me/alpha" })],
      sessions: [],
      pinned: ["/home/me/empty-repo"],
    });
    expect(
      buildInbox(quiet, { pinned: ["/home/me/empty-repo"], filter: "all", statusOf }).sections.map(
        (section) => section.label,
      ),
    ).toEqual(["alpha"]);
  });

  it("takes the row's status from statusOf, a pending resume as Working", () => {
    const pending = buildInbox(groups, {
      pinned: [R],
      filter: "working",
      statusOf: (row) => agentStatus(row.agent, row.key === "old"),
    });
    expect(pending.counts.working).toBe(2);
    expect(pending.sections.flatMap((s) => s.rows.map((item) => item.row.key))).toEqual([
      "run",
      "old",
    ]);
  });
});

describe("rowMeta", () => {
  const item = (key: string) =>
    inbox()
      .sections.flatMap((section) => section.rows)
      .find((row) => row.row.key === key) as NonNullable<
      ReturnType<typeof inbox>["sections"][number]["rows"][number]
    >;

  it("says Waiting for you or Failed, then the group, for rows under Needs you", () => {
    expect(rowMeta(item("ask"), {})).toEqual({
      status: { tone: "input", text: "Waiting for you" },
      rest: "alpha",
    });
    expect(rowMeta(item("fail"), {})).toEqual({
      status: { tone: "failed", text: "Failed" },
      rest: "pi-code",
    });
  });

  it("shows the branch when known, else the checkout's name, without the group it's in", () => {
    expect(rowMeta(item("run"), {})).toEqual({ rest: "main" });
    expect(rowMeta(item("run"), { [`${R}/main`]: "feature/x" })).toEqual({ rest: "feature/x" });
    expect(rowMeta(item("idle"), {})).toEqual({ rest: "" });
    expect(rowMeta(item("idle"), { "/home/me/beta": "main" })).toEqual({ rest: "main" });
  });
});
