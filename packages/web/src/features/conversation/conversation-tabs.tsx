import { useMutation, useMutationState, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { LoaderIcon, PlusIcon } from "lucide-react";
import { type ReactNode, useCallback, useMemo } from "react";
import { toast } from "sonner";
import { StatusMark } from "@/components/agent-status";
import { Button } from "@/components/ui/button";
import { useOpenAgent, useShowOpenedAgent } from "@/features/catalog/use-open-agent";
import { DeleteButton } from "@/features/sessions/delete-conversation";
import {
  canStartIn,
  rowOpenable,
  type SidebarFolder,
  type SidebarRow,
  tabOrder,
} from "@/features/sidebar/sidebar-model";
import { type AgentStatusKind, agentStatus } from "@/lib/agent-status";
import { isLive } from "@/lib/agents";
import { errorMessage, openAgent, restartAgent } from "@/lib/api";
import { cn } from "@/lib/utils";

const REOPEN_KEY = ["conversation", "reopen"] as const;

/**
 * Opens a conversation by its kind: navigates to a live agent, restarts an exited one
 * (`POST /api/agents/:id/restart`) or resumes a session (`POST /api/agents { sessionFile }`),
 * then shows it; failures toast. The tabs, the sidebar's rows and ⌘K N/P share one request:
 * `pending` is the row being restarted or resumed from any of them, and `open` does nothing
 * while it runs, so two opens never race to decide where the user lands.
 */
export function useOpenConversation() {
  const navigate = useNavigate();
  const show = useShowOpenedAgent();
  const queryClient = useQueryClient();
  const { mutate } = useMutation({
    mutationKey: REOPEN_KEY,
    mutationFn: (row: SidebarRow) =>
      row.agent !== undefined
        ? restartAgent(row.agent.id)
        : openAgent({ sessionFile: row.sessionFile }),
    onSuccess: (agent) => show(agent),
    onError: (error) => {
      toast.error(errorMessage(error));
    },
  });
  const pending = useMutationState({
    filters: { mutationKey: REOPEN_KEY, status: "pending" },
    select: (mutation) => mutation.state.variables as SidebarRow,
  })[0];
  const open = useCallback(
    (row: SidebarRow) => {
      if (queryClient.isMutating({ mutationKey: REOPEN_KEY }) > 0) return;
      if (row.agent !== undefined && isLive(row.agent)) {
        void navigate({ to: "/agents/$agentId", params: { agentId: row.agent.id } });
      } else mutate(row);
    },
    [navigate, mutate, queryClient],
  );
  return { open, pending };
}

/**
 * A conversation row's own element, in the tabs, the sidebar and the inbox: a link to a live
 * agent; any other a button that opens it through `onOpen` (`useOpenConversation`'s restart or
 * resume), off while `busy` or not `rowOpenable`. `onSelect` follows either.
 */
export function ConversationOpener({
  row,
  busy,
  current = false,
  title,
  className,
  onOpen,
  onSelect,
  children,
}: {
  row: SidebarRow;
  busy: boolean;
  current?: boolean;
  title?: string | undefined;
  className: string;
  onOpen(row: SidebarRow): void;
  onSelect?: () => void;
  children: ReactNode;
}) {
  const ariaCurrent = current ? "page" : undefined;
  if (row.agent !== undefined && isLive(row.agent)) {
    return (
      <Link
        to="/agents/$agentId"
        params={{ agentId: row.agent.id }}
        disabled={busy}
        aria-current={ariaCurrent}
        title={title}
        className={className}
        onClick={onSelect}
      >
        {children}
      </Link>
    );
  }
  return (
    <button
      type="button"
      disabled={busy || !rowOpenable(row)}
      aria-current={ariaCurrent}
      title={title}
      className={className}
      onClick={() => {
        onOpen(row);
        onSelect?.();
      }}
    >
      {children}
    </button>
  );
}

/**
 * A tab's mark: `agentStatus`, except an exited agent shows none (Closed) even with an unseen
 * Finished or Failed run, until its restart runs.
 */
function tabStatus(row: SidebarRow, pending: boolean): AgentStatusKind {
  if (row.agent !== undefined && !isLive(row.agent) && !pending) return "closed";
  return agentStatus(row.agent, pending);
}

/** A stable ref callback, so it runs only when the current tab's element changes. */
const scrollIntoView = (tab: HTMLElement | null) => {
  tab?.scrollIntoView?.({ block: "nearest", inline: "nearest" });
};

const selectorClass =
  "flex h-full min-w-0 flex-1 items-center gap-2 rounded-md pl-2 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring/50 focus-visible:ring-inset disabled:opacity-70";

/**
 * The folder's conversations as tabs (`tabOrder`) in the desktop header, the route's agent
 * (`agentId`) the current one, marked and scrolled into view. A tab opens its conversation by kind
 * (`useOpenConversation`), except a session or exited agent in a missing folder; every tab is off
 * while a restart or resume runs. Each has a `×` (Delete), shown with a fine pointer on the
 * current, hovered or focused one. Then "+" (`POST /api/agents { cwd }`), only for a folder on disk
 * that isn't a container (none while `folder` is unknown), inside the scroll after the last tab.
 * Tabs scroll sideways once they overflow.
 */
export function ConversationTabs({
  folder,
  agentId,
}: {
  folder: SidebarFolder | undefined;
  agentId?: string | undefined;
}) {
  const tabs = useMemo(() => tabOrder(folder?.rows ?? []), [folder]);
  const conversation = useOpenConversation();
  const start = useOpenAgent();
  const busy = conversation.pending !== undefined;

  const plus = canStartIn(folder) && (
    <Button
      variant="ghost"
      size="icon"
      className="shrink-0 focus-visible:ring-inset"
      aria-label={`New conversation in ${folder.label}`}
      disabled={start.isPending}
      onClick={() => start.mutate({ cwd: folder.cwd })}
    >
      {start.isPending ? <LoaderIcon className="animate-spin" /> : <PlusIcon />}
    </Button>
  );

  return (
    <nav
      aria-label="Conversation tabs"
      className="no-scrollbar flex min-w-0 flex-1 items-center gap-0.5 overflow-x-auto"
    >
      {tabs.map((row) => {
        const current = row.agent !== undefined && row.agent.id === agentId;
        const status = tabStatus(row, conversation.pending?.key === row.key);
        const content = (
          <>
            {status !== "closed" && (
              <span className="flex size-4 shrink-0 items-center justify-center">
                <StatusMark status={status} />
              </span>
            )}
            <span className="min-w-0 truncate">{row.title}</span>
          </>
        );
        return (
          <div
            key={row.key}
            ref={current ? scrollIntoView : undefined}
            data-testid="conversation-tab"
            className={cn(
              "group/tab flex h-8 max-w-52 min-w-28 shrink-0 items-center rounded-md text-sm text-subtle-foreground hover:bg-accent hover:text-foreground",
              current && "bg-sidebar-accent text-foreground hover:bg-sidebar-accent",
            )}
          >
            <ConversationOpener
              row={row}
              busy={busy}
              current={current}
              title={row.title}
              className={selectorClass}
              onOpen={conversation.open}
            >
              {content}
            </ConversationOpener>
            <DeleteButton
              title={row.title}
              agent={row.agent}
              file={row.sessionFile}
              className={cn(
                "mr-1 transition-none focus-visible:ring-inset",
                !current &&
                  "pointer-fine:not-group-hover/tab:not-group-has-focus-visible/tab:opacity-0",
              )}
            />
          </div>
        );
      })}
      {plus}
    </nav>
  );
}
