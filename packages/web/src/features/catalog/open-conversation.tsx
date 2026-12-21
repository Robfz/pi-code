import { useMutation, useMutationState, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { type ReactNode, useCallback } from "react";
import { toast } from "sonner";
import { rowOpenable, type SidebarRow } from "@/features/sidebar/sidebar-model";
import { isLive } from "@/lib/agents";
import { errorMessage, openAgent, restartAgent } from "@/lib/api";
import { useShowOpenedAgent } from "./use-open-agent";

const REOPEN_KEY = ["conversation", "reopen"] as const;

/**
 * Opens a conversation by its kind: navigates to a live agent, restarts an exited one
 * (`POST /api/agents/:id/restart`) or resumes a session (`POST /api/agents { sessionFile }`),
 * then shows it; failures toast. The sidebar's rows, the inbox and ⌘K [ / ] share one request:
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
 * A conversation row's own element, in the sidebar and the inbox: a link to a live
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
