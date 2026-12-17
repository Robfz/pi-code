import type { AgentInfo, OpenAgentBody } from "@pi-code/protocol";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { toast } from "sonner";
import { useReviewStore } from "@/features/review/review-state";
import { errorMessage, openAgent } from "@/lib/api";
import { useIsDesktop } from "@/lib/use-media-query";

/**
 * What follows a request that returns a new or existing agent: `onOpened` (e.g. to hand the
 * composer a draft), refetch the session lists, then navigate to the conversation. A new
 * conversation (`isNew`) opens with the desktop review pane.
 */
export function useShowOpenedAgent(onOpened?: (agent: AgentInfo) => void) {
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const desktop = useIsDesktop();
  return (agent: AgentInfo, isNew = false) => {
    if (isNew && desktop) useReviewStore.getState().openPane(agent.id);
    onOpened?.(agent);
    void queryClient.invalidateQueries({ queryKey: ["sessions"] });
    void navigate({ to: "/agents/$agentId", params: { agentId: agent.id } });
  };
}

/**
 * `POST /api/agents` (new conversation in a folder, or resume a session — the server returns
 * the existing agent when the session is already open), then `useShowOpenedAgent`; failures
 * toast.
 */
export function useOpenAgent({ onOpened }: { onOpened?: (agent: AgentInfo) => void } = {}) {
  const show = useShowOpenedAgent(onOpened);
  return useMutation({
    mutationFn: (body: OpenAgentBody) => openAgent(body),
    onSuccess: (agent, body) => show(agent, "cwd" in body),
    onError: (error) => {
      toast.error(errorMessage(error));
    },
  });
}
