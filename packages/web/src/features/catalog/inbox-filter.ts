/**
 * The conversation lists' status filters, shared by the phone inbox (`buildInbox`) and the
 * desktop sidebar (`buildSidebarList`): All, Working, Needs you and Done, the status each row
 * counts under (`tileOf`), and a row's meta line (`rowMeta`).
 */

import { checkoutName } from "@/features/catalog/listing-groups";
import type { SidebarRow } from "@/features/sidebar/sidebar-model";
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

export type FilterCounts = Record<InboxFilter, number>;

export function emptyCounts(): FilterCounts {
  return { all: 0, working: 0, input: 0, done: 0 };
}

/** Counts a row of `status` under All and its tile in `counts`; returns the tile. */
export function countRow(
  counts: FilterCounts,
  status: AgentStatusKind,
): Exclude<InboxFilter, "all"> | undefined {
  const tile = tileOf(status);
  counts.all++;
  if (tile !== undefined) counts[tile]++;
  return tile;
}

export interface InboxRow {
  row: SidebarRow;
  status: AgentStatusKind;
  /** The label of the row's group, set where the row is listed outside it (Needs you, Active). */
  folder?: string;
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
