import type { CodeRef } from "@pi-code/protocol";
import { useNavigate } from "@tanstack/react-router";
import { useCallback } from "react";
import { toast } from "sonner";
import { errorMessage, isApiRequestError, openPr } from "@/lib/api";
import { useIsDesktop } from "@/lib/use-media-query";
import { useConversation, useConversationStore, useLiveRegistry } from "@/store/context";
import { prsOf } from "./pr";
import { prTab, useReviewStore } from "./review-state";

/**
 * Opens a reference's lines in the Files tab (`docs/design/07-code-review.md`, "Opening"): in the
 * review pane on desktop, on the review page on phones. A version-named reference opens the file
 * as committed in that version.
 */
export function useOpenReference(): (ref: CodeRef) => void {
  const agentId = useConversation((s) => s.agentId);
  const desktop = useIsDesktop();
  const navigate = useNavigate();
  return useCallback(
    (ref: CodeRef) => {
      const review = useReviewStore.getState();
      review.openFile(agentId, ref.path, { start: ref.start, end: ref.end }, ref.rev);
      if (desktop) review.openPane(agentId);
      else void navigate({ to: "/agents/$agentId/diff", params: { agentId } });
    },
    [agentId, desktop, navigate],
  );
}

/**
 * Opens PR `number`'s tab (`docs/design/10-pr-review.md`, "Opening a PR"), sending the agent
 * nothing: a PR not open in the conversation is opened first (fetched and pinned by the server).
 * The tab shows in the review pane on desktop, on the review page on phones. A number that isn't
 * a PR is a toast.
 */
export function useOpenPr(): (number: number) => void {
  const agentId = useConversation((s) => s.agentId);
  const store = useConversationStore();
  const { live } = useLiveRegistry();
  const desktop = useIsDesktop();
  const navigate = useNavigate();
  return useCallback(
    async (number: number) => {
      const file = store.getState().agent.sessionFile;
      const open = prsOf(live.getState(), file).some((pr) => pr.number === number);
      try {
        if (!open) await openPr(agentId, number);
      } catch (error) {
        toast.error(`Couldn't open #${number}: ${errorMessage(error)}`);
        return;
      }
      const review = useReviewStore.getState();
      if (desktop) review.openPane(agentId, prTab(number));
      else {
        review.setTab(agentId, prTab(number));
        void navigate({ to: "/agents/$agentId/diff", params: { agentId } });
      }
    },
    [agentId, desktop, live, navigate, store],
  );
}

/**
 * Opens the tabs of the PRs a sent message names (`#<number>`, each once, in order), sending the
 * agent nothing: the open route runs for each in turn, a PR already open included. On desktop the
 * review pane then shows the last one that opened. Failures are silent: the message went to the
 * agent as typed. A number that isn't a PR is skipped; any other failure (no GitHub `origin`, `gh`
 * logged out, the network) would fail the remaining numbers too, so it ends the opens. The server
 * opens each PR in the agent's session of the moment, so once the agent moves to another session
 * than `sessionFile`, the one the message went to, the remaining opens and the focus are dropped.
 */
export function useOpenSentPrs(): (
  sessionFile: string | undefined,
  numbers: readonly number[],
) => Promise<void> {
  const agentId = useConversation((s) => s.agentId);
  const store = useConversationStore();
  const desktop = useIsDesktop();
  return useCallback(
    async (sessionFile: string | undefined, numbers: readonly number[]) => {
      const moved = () => store.getState().agent.sessionFile !== sessionFile;
      let opened: number | undefined;
      for (const number of numbers) {
        if (moved()) return;
        try {
          await openPr(agentId, number);
          opened = number;
        } catch (error) {
          if (!isApiRequestError(error, "pr_not_found")) break;
        }
      }
      if (moved()) return;
      if (desktop && opened !== undefined) {
        useReviewStore.getState().openPane(agentId, prTab(opened));
      }
    },
    [agentId, desktop, store],
  );
}
