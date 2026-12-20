import {
  ActivityIcon,
  CircleCheckIcon,
  LayersIcon,
  type LucideIcon,
  MessageCircleMoreIcon,
} from "lucide-react";
import type { SidebarRow } from "@/features/sidebar/sidebar-model";
import type { AgentStatusKind } from "@/lib/agent-status";
import { cn } from "@/lib/utils";
import { type InboxFilter, rowMeta } from "./inbox-filter";

/** Each filter's icon, on the phone inbox's tiles and the desktop sidebar's chips. */
export const FILTER_ICON: Record<InboxFilter, LucideIcon> = {
  all: LayersIcon,
  working: ActivityIcon,
  input: MessageCircleMoreIcon,
  done: CircleCheckIcon,
};

/**
 * A conversation row's meta line (`rowMeta`): its status (amber or red) or branch, then its
 * group's label (`folder`) where it's listed outside its group.
 */
export function RowMeta({
  row,
  status,
  folder,
  branches,
}: {
  row: SidebarRow;
  status: AgentStatusKind;
  folder?: string | undefined;
  branches: Readonly<Record<string, string>>;
}) {
  const meta = rowMeta({ row, status, ...(folder !== undefined && { folder }) }, branches);
  return (
    <>
      {meta.status && (
        <span
          className={cn(
            "font-medium",
            meta.status.tone === "input" ? "text-status-input-text" : "text-status-error-text",
          )}
        >
          {meta.status.text}
        </span>
      )}
      {meta.status && meta.rest !== "" && " · "}
      {meta.rest}
    </>
  );
}
