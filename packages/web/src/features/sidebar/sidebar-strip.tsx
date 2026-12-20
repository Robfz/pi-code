import { Link, useParams } from "@tanstack/react-router";
import { SlidersHorizontalIcon, SquarePenIcon } from "lucide-react";
import { type ReactNode, useMemo, useState } from "react";
import { StatusDot } from "@/components/agent-status";
import { RoundButton } from "@/components/round-button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { ProjectPicker } from "@/features/catalog/project-picker";
import { agentStatus, STATUS_LABEL } from "@/lib/agent-status";
import { cn } from "@/lib/utils";
import { ConnectionIndicator } from "./connection-indicator";
import { activeRows } from "./sidebar-model";
import { useOverviewGroups } from "./use-overview";

/** Positions with a number: the ⌘K 1–9 slots. */
const NUMBERED = 9;

/**
 * The collapsed sidebar (52px, on the shell's backdrop): `toggle` at the top; the live
 * conversations (`activeRows`) as round links, the first nine numbered by their ⌘K slot with the status dot
 * (`StatusDot`) on their corner, later ones the dot alone, the current one in the accent tint;
 * then the connection, New conversation (the project picker) and Settings.
 */
export function SidebarStrip({ toggle }: { toggle: ReactNode }) {
  const groups = useOverviewGroups();
  const active = useMemo(() => activeRows(groups), [groups]);
  const currentId = useParams({ strict: false }).agentId;
  const [pickerOpen, setPickerOpen] = useState(false);
  return (
    <>
      <div className="titlebar flex shrink-0 justify-center pt-[max(0.5rem,env(titlebar-area-height,0px))] pb-1">
        {toggle}
      </div>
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
                    "relative flex size-(--btn) shrink-0 items-center justify-center rounded-full text-meta font-medium text-subtle-foreground tabular-nums outline-none transition-colors duration-(--t-fast) focus-visible:ring-2 focus-visible:ring-ring/50",
                    current
                      ? "bg-[color-mix(in_oklab,var(--brand)_14%,var(--fill))] text-foreground"
                      : "hover:bg-chip",
                  )}
                >
                  {position > NUMBERED ? (
                    <StatusDot status={status} />
                  ) : (
                    <>
                      {position}
                      <span className="absolute -top-0.5 -right-0.5">
                        <StatusDot status={status} />
                      </span>
                    </>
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
      <div className="flex flex-col items-center gap-1 pb-2">
        <span className="flex size-(--btn) items-center justify-center">
          <ConnectionIndicator compact />
        </span>
        <RoundButton
          quiet
          aria-label="New conversation"
          title="New conversation"
          onClick={() => setPickerOpen(true)}
        >
          <SquarePenIcon />
        </RoundButton>
        <RoundButton quiet asChild>
          <Link to="/settings" aria-label="Settings" title="Settings">
            <SlidersHorizontalIcon />
          </Link>
        </RoundButton>
      </div>
      <ProjectPicker open={pickerOpen} onOpenChange={setPickerOpen} />
    </>
  );
}
