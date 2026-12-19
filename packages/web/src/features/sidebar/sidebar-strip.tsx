import { Link, useParams } from "@tanstack/react-router";
import { FolderPlusIcon, LoaderCircleIcon, SettingsIcon } from "lucide-react";
import { type ReactNode, useMemo, useState } from "react";
import { StatusMark } from "@/components/agent-status";
import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { ProjectPicker } from "@/features/catalog/project-picker";
import { type AgentStatusKind, agentStatus, STATUS_LABEL } from "@/lib/agent-status";
import { cn } from "@/lib/utils";
import { ConnectionIndicator } from "./connection-indicator";
import { activeRows } from "./sidebar-model";
import { useOverviewGroups } from "./use-overview";

/** The colour of an Active entry's number, by status. */
const TINT: Partial<Record<AgentStatusKind, string>> = {
  input: "text-status-input-text",
  failed: "text-status-error-text",
  finished: "text-status-done-text",
  idle: "text-status-idle",
};

/** Positions with a number: the ⌘K 1–9 slots. */
const NUMBERED = 9;

/**
 * The collapsed docked sidebar's contents: `toggle` at the top; the Active list
 * (`activeRows`) as square links, the first nine numbered by their ⌘K slot and tinted by status
 * (Working: the number inside the spinner), later ones their status mark alone; then the
 * connection, Open folder (the project picker) and Settings.
 */
export function SidebarStrip({ toggle }: { toggle: ReactNode }) {
  const groups = useOverviewGroups();
  const active = useMemo(() => activeRows(groups), [groups]);
  const currentId = useParams({ strict: false }).agentId;
  const [pickerOpen, setPickerOpen] = useState(false);
  return (
    <>
      {toggle}
      <nav
        aria-label="Active conversations"
        className="no-scrollbar flex min-h-0 w-full flex-1 flex-col items-center gap-1 overflow-y-auto py-2"
      >
        {active.map((row, index) => {
          const position = index + 1;
          const status = agentStatus(row.agent);
          const current = row.agent.id === currentId;
          return (
            <Tooltip key={row.key}>
              <TooltipTrigger asChild>
                <Link
                  to="/agents/$agentId"
                  params={{ agentId: row.agent.id }}
                  aria-label={`${position} ${row.title} (${row.project}), ${STATUS_LABEL[status]}`}
                  aria-current={current ? "page" : undefined}
                  className={cn(
                    "flex size-8 shrink-0 items-center justify-center rounded-md text-xs font-medium tabular-nums outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring/50",
                    current && "bg-sidebar-accent hover:bg-sidebar-accent",
                  )}
                >
                  {position > NUMBERED ? (
                    <StatusMark status={status} />
                  ) : status === "working" ? (
                    <span className="relative flex size-6 items-center justify-center text-muted-foreground">
                      <LoaderCircleIcon aria-hidden className="absolute size-6 animate-spin" />
                      {position}
                    </span>
                  ) : (
                    <span className={TINT[status]}>{position}</span>
                  )}
                </Link>
              </TooltipTrigger>
              <TooltipContent side="right">
                {row.title} · {row.project}
              </TooltipContent>
            </Tooltip>
          );
        })}
      </nav>
      <div className="flex flex-col items-center gap-1 pb-[max(0.5rem,env(safe-area-inset-bottom))]">
        <span className="flex size-8 items-center justify-center">
          <ConnectionIndicator compact />
        </span>
        <Button
          variant="ghost"
          size="icon"
          aria-label="Open folder"
          title="Open folder"
          onClick={() => setPickerOpen(true)}
        >
          <FolderPlusIcon />
        </Button>
        <Button variant="ghost" size="icon" asChild>
          <Link to="/settings" aria-label="Settings" title="Settings">
            <SettingsIcon />
          </Link>
        </Button>
      </div>
      <ProjectPicker open={pickerOpen} onOpenChange={setPickerOpen} title="Open folder" />
    </>
  );
}
