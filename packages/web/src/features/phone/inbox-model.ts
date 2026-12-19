/**
 * The phone inbox's model (`docs/design/03-web-client.md`, "Inbox"): the overview's rows under
 * four filters, with "Needs you" first and then the overview's groups in their order.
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
  counts: FilterCounts;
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
  const counts = emptyCounts();
  const shown = (row: InboxRow) => filter === "all" || tileOf(row.status) === filter;
  const needs: InboxRow[] = [];
  const isPinned = new Set(pinned);
  const sections: InboxSection[] = [];
  for (const group of groups) {
    const rows: InboxRow[] = [];
    for (const row of allRows(group)) {
      const status = statusOf(row);
      if (countRow(counts, status) === "input") needs.push({ row, status, folder: group.label });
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
