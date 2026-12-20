/**
 * The phone inbox's model (`docs/design/03-web-client.md`, "Inbox"): the overview's rows under
 * four filters, with "Needs you" first, then "Active", then the overview's groups in their order.
 */

import { compareRecency } from "@pi-code/protocol";
import {
  countRow,
  emptyCounts,
  type FilterCounts,
  type InboxFilter,
  type InboxRow,
  tileOf,
} from "@/features/catalog/inbox-filter";
import { allRows, type SidebarGroup, type SidebarRow } from "@/features/sidebar/sidebar-model";
import type { AgentStatusKind } from "@/lib/agent-status";
import { isLive } from "@/lib/agents";

export interface InboxSection {
  key: string;
  /** Needs you, Active, a pinned repo, or any other group. */
  kind: "needs" | "active" | "pinned" | "group";
  label: string;
  /** The overview group, for every section but Needs you and Active. */
  group?: SidebarGroup;
  rows: InboxRow[];
}

export interface Inbox {
  sections: InboxSection[];
  /** Every row's tile, counted before filtering. */
  counts: FilterCounts;
}

const byRecency = (a: InboxRow, b: InboxRow) => compareRecency(a.row.recency, b.row.recency);

/**
 * The inbox of `groups` (`overviewGroups`), each row in one section: rows needing the user (Needs
 * input or Failed) under Needs you, the other live agents' rows under Active, then each group
 * with its remaining rows, its checkouts' included. Every section lists its rows most recent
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
  const counts = emptyCounts();
  const shown = (row: InboxRow) => filter === "all" || tileOf(row.status) === filter;
  const needs: InboxRow[] = [];
  const active: InboxRow[] = [];
  const isPinned = new Set(pinned);
  const sections: InboxSection[] = [];
  for (const group of groups) {
    const rows: InboxRow[] = [];
    for (const row of allRows(group)) {
      const status = statusOf(row);
      if (countRow(counts, status) === "input") needs.push({ row, status, folder: group.label });
      else if (row.agent !== undefined && isLive(row.agent))
        active.push({ row, status, folder: group.label });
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
  sections.unshift(
    { key: "needs", kind: "needs", label: "Needs you", rows: needs.filter(shown).sort(byRecency) },
    { key: "active", kind: "active", label: "Active", rows: active.filter(shown).sort(byRecency) },
  );
  return { sections: sections.filter((section) => section.rows.length > 0), counts };
}
