import { Link } from "@tanstack/react-router";
import { useMemo } from "react";
import { useShallow } from "zustand/react/shallow";
import { StatusMark } from "@/components/agent-status";
import { overviewGroups, tabRows } from "@/features/sidebar/sidebar-model";
import { agentStatus } from "@/lib/agent-status";
import { cn } from "@/lib/utils";
import { useLive } from "@/store/context";

/** A stable ref callback, so it runs only when the current tab's element changes. */
const scrollIntoView = (tab: HTMLElement | null) => {
  tab?.scrollIntoView?.({ block: "nearest", inline: "nearest" });
};

/**
 * The live conversations as tabs (`tabRows`), each its status mark and title, the current one
 * (`agentId`) selected and scrolled into view. They scroll sideways once they overflow.
 */
export function ConversationTabs({ agentId }: { agentId: string }) {
  const { agents, sessions, sidebar } = useLive(
    useShallow((s) => ({ agents: s.agents, sessions: s.sessions, sidebar: s.sidebar })),
  );
  const tabs = useMemo(
    () => tabRows(overviewGroups({ agents, sessions, sidebar }), agentId),
    [agents, sessions, sidebar, agentId],
  );
  return (
    // Full height and inset so the tabs' focus rings clear the scroll clip.
    <div
      role="tablist"
      aria-label="Conversations"
      className="no-scrollbar flex min-w-0 flex-1 items-center gap-0.5 self-stretch overflow-x-auto px-0.5"
    >
      {tabs.map((row) => {
        const selected = row.agent.id === agentId;
        return (
          <Link
            key={row.key}
            to="/agents/$agentId"
            params={{ agentId: row.agent.id }}
            role="tab"
            aria-selected={selected}
            ref={selected ? scrollIntoView : undefined}
            title={row.title}
            className={cn(
              "flex h-8 max-w-52 min-w-28 items-center gap-2 rounded-md px-2 text-sm text-subtle-foreground outline-none hover:bg-accent hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/50",
              selected && "bg-sidebar-accent text-foreground hover:bg-sidebar-accent",
            )}
          >
            <span className="flex size-4 shrink-0 items-center justify-center">
              <StatusMark status={agentStatus(row.agent)} />
            </span>
            <span className="min-w-0 truncate">{row.title}</span>
          </Link>
        );
      })}
    </div>
  );
}
