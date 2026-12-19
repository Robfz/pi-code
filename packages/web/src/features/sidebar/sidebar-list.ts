/**
 * The desktop sidebar's list (`docs/design/05-desktop.md`, "Sidebar"): the overview's groups
 * under the phone inbox's four filters (`tileOf`), with the rows needing the user under "Needs
 * you" first, and a search on titles.
 */

import { compareRecency } from "@pi-code/protocol";
import {
  countRow,
  emptyCounts,
  type FilterCounts,
  type InboxFilter,
  type InboxRow,
} from "@/features/catalog/inbox-filter";
import type { RepoGroup, WorktreeGroup } from "@/features/catalog/listing-groups";
import type { AgentStatusKind } from "@/lib/agent-status";
import type { SidebarGroup, SidebarRow } from "./sidebar-model";

/** A group as the sidebar lists it: the overview's group and the rows it shows. */
export interface SidebarListGroup {
  /** The overview's group, unfiltered: its structure, labels, folders and marks. */
  group: SidebarGroup;
  /** The rows shown under the group itself: a folder's, or a repo's container's. */
  items: InboxRow[];
  /** A repo's checkouts shown, each with the rows it shows. */
  worktrees: { worktree: WorktreeGroup<SidebarRow>; items: InboxRow[] }[];
}

export interface SidebarList {
  /** Rows needing input or failed, most recent first, each with its group's label. */
  needs: InboxRow[];
  /** The groups with the rows they show; see `buildSidebarList`. */
  groups: SidebarListGroup[];
  /** Each filter's rows among those the search keeps, before the filter applies. */
  counts: FilterCounts;
  /** A filter or search applies. */
  filtering: boolean;
}

/**
 * Whether a repo lists its checkouts under their own rows: it has container conversations or
 * linked worktrees. Otherwise its main checkout's conversations sit under the repo's label.
 */
export function nestsCheckouts(group: RepoGroup<SidebarRow>): boolean {
  return group.items.length > 0 || group.worktrees.some((w) => w.role === "worktree");
}

/**
 * The sidebar's list of `groups` (`overviewGroups`): rows the search (`query`, on titles,
 * case-insensitively) and the filter keep, a row needing the user (Needs input or Failed) only
 * under Needs you while in that state, every other one in its group. Groups keep their order and
 * structure; a plain folder left without rows drops out, and while a filter or search applies so
 * does any checkout, repo or folder showing none. `statusOf` is the row's status (`agentStatus`,
 * with its resume or restart pending).
 */
export function buildSidebarList(
  groups: readonly SidebarGroup[],
  {
    filter,
    query,
    statusOf,
  }: {
    filter: InboxFilter;
    query: string;
    statusOf: (row: SidebarRow) => AgentStatusKind;
  },
): SidebarList {
  const counts = emptyCounts();
  const needs: InboxRow[] = [];
  const needle = query.trim().toLowerCase();
  const filtering = filter !== "all" || needle !== "";
  /** The rows of `rows` shown in their group, counting and collecting Needs you on the way. */
  const keep = (rows: readonly SidebarRow[], folder: string) => {
    const kept: InboxRow[] = [];
    for (const row of rows) {
      if (needle !== "" && !row.title.toLowerCase().includes(needle)) continue;
      const status = statusOf(row);
      const tile = countRow(counts, status);
      if (filter !== "all" && tile !== filter) continue;
      if (tile === "input") needs.push({ row, status, folder });
      else kept.push({ row, status });
    }
    return kept;
  };

  const shown: SidebarListGroup[] = [];
  for (const group of groups) {
    const items = keep(group.items, group.label);
    if (group.kind === "folder") {
      if (items.length > 0) shown.push({ group, items, worktrees: [] });
      continue;
    }
    const worktrees = group.worktrees
      .map((worktree) => ({ worktree, items: keep(worktree.items, group.label) }))
      .filter((worktree) => !filtering || worktree.items.length > 0);
    if (filtering && items.length === 0 && worktrees.length === 0) continue;
    shown.push({ group, items, worktrees });
  }
  needs.sort((a, b) => compareRecency(a.row.recency, b.row.recency));
  return { needs, groups: shown, counts, filtering };
}
