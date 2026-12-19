/**
 * The phone inbox's model (`docs/design/03-web-client.md`, "Inbox"): the overview's rows under
 * four filters, with "Needs you" first and then the overview's groups in their order.
 */

import { compareRecency } from "@pi-code/protocol";
import { checkoutName } from "@/features/catalog/listing-groups";
import { allRows, type SidebarGroup, type SidebarRow } from "@/features/sidebar/sidebar-model";
import type { AgentStatusKind } from "@/lib/agent-status";

export type InboxFilter = "all" | "working" | "input" | "done";

export const INBOX_FILTERS: readonly InboxFilter[] = ["all", "working", "input", "done"];

export const FILTER_LABEL: Record<InboxFilter, string> = {
  all: "All",
  working: "Working",
  input: "Needs you",
  done: "Done",
};

/** The tile a status counts under besides All: Needs you holds Failed too; Idle and Closed none. */
export function tileOf(status: AgentStatusKind): Exclude<InboxFilter, "all"> | undefined {
  switch (status) {
    case "working":
      return "working";
    case "input":
    case "failed":
      return "input";
    case "finished":
      return "done";
    default:
      return undefined;
  }
}

export interface InboxRow {
  row: SidebarRow;
  status: AgentStatusKind;
  /** The label of the row's group, set where the row is listed outside it (Needs you). */
  folder?: string;
}

export interface InboxSection {
  key: string;
  /** Needs you, a pinned repo, or any other group. */
  kind: "needs" | "pinned" | "group";
  label: string;
  /** The overview group, for every section but Needs you. */
  group?: SidebarGroup;
  rows: InboxRow[];
}

export interface Inbox {
  sections: InboxSection[];
  /** Every row's tile, counted before filtering. */
  counts: Record<InboxFilter, number>;
}

const byRecency = (a: InboxRow, b: InboxRow) => compareRecency(a.row.recency, b.row.recency);

/**
 * The inbox of `groups` (`overviewGroups`): rows needing the user (Needs input or Failed) only
 * under Needs you, then each group with its other rows, its checkouts' included, most recent
 * first. `filter` keeps the rows of one tile; sections left empty are dropped. `statusOf` is the
 * row's status (`agentStatus`, with its resume or restart pending).
 */
export function buildInbox(
  groups: readonly SidebarGroup[],
  {
    pinned,
    filter,
    statusOf,
  }: {
    pinned: readonly string[];
    filter: InboxFilter;
    statusOf: (row: SidebarRow) => AgentStatusKind;
  },
): Inbox {
  const counts: Record<InboxFilter, number> = { all: 0, working: 0, input: 0, done: 0 };
  const shown = (row: InboxRow) => filter === "all" || tileOf(row.status) === filter;
  const needs: InboxRow[] = [];
  const isPinned = new Set(pinned);
  const sections: InboxSection[] = [];
  for (const group of groups) {
    const rows: InboxRow[] = [];
    for (const row of allRows(group)) {
      const status = statusOf(row);
      const tile = tileOf(status);
      counts.all++;
      if (tile !== undefined) counts[tile]++;
      if (tile === "input") needs.push({ row, status, folder: group.label });
      else rows.push({ row, status });
    }
    sections.push({
      key: `${group.kind}:${group.kind === "folder" ? group.cwd : group.repo}`,
      kind: group.kind === "repo" && isPinned.has(group.repo) ? "pinned" : "group",
      label: group.label,
      group,
      rows: rows.filter(shown).sort(byRecency),
    });
  }
  sections.unshift({
    key: "needs",
    kind: "needs",
    label: "Needs you",
    rows: needs.filter(shown).sort(byRecency),
  });
  return { sections: sections.filter((section) => section.rows.length > 0), counts };
}

/**
 * A row's meta line: "Waiting for you" (Needs input) or "Failed" as its status, else the row's
 * branch when known (`branches`, the live folders'), else its checkout's name; then its group's
 * label when it's listed outside its group.
 */
export function rowMeta(
  { row, status, folder }: InboxRow,
  branches: Readonly<Record<string, string>>,
): { status?: { tone: "input" | "failed"; text: string }; rest: string } {
  const checkout =
    row.layout && row.layout.role !== "container"
      ? checkoutName(row.layout.repo, row.cwd)
      : undefined;
  const lead =
    status === "input"
      ? { tone: "input" as const, text: "Waiting for you" }
      : status === "failed"
        ? { tone: "failed" as const, text: "Failed" }
        : undefined;
  const rest = [lead ? undefined : (branches[row.cwd] ?? checkout), folder]
    .filter((part) => part !== undefined)
    .join(" · ");
  return lead ? { status: lead, rest } : { rest };
}
