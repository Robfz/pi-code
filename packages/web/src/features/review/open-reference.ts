import type { CodeRef } from "@pi-code/protocol";
import { useNavigate } from "@tanstack/react-router";
import { useCallback } from "react";
import { toast } from "sonner";
import { errorMessage, isApiRequestError, openPr } from "@/lib/api";
import { useIsDesktop } from "@/lib/use-media-query";
import { useConversation, useConversationStore, useLiveRegistry } from "@/store/context";
import { prsOf } from "./pr";
import { prTab, type ReviewTab, useReviewStore } from "./review-state";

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
 * Shows the conversation's review on `tab`: the review pane on desktop, the review page
 * (`/agents/$agentId/diff`) on phones.
 */
function useShowReviewTab(): (tab: ReviewTab) => void {
  const agentId = useConversation((s) => s.agentId);
  const desktop = useIsDesktop();
  const navigate = useNavigate();
  return useCallback(
    (tab: ReviewTab) => {
      const review = useReviewStore.getState();
      if (desktop) review.openPane(agentId, tab);
      else {
        review.setTab(agentId, tab);
        void navigate({ to: "/agents/$agentId/diff", params: { agentId } });
      }
    },
    [agentId, desktop, navigate],
  );
}

/** Opens the Changes tab: in the review pane on desktop, on the review page on phones. */
export function useOpenChanges(): () => void {
  const show = useShowReviewTab();
  return useCallback(() => show("changes"), [show]);
}

/**
 * Opens PR `number`'s tab (`docs/design/10-pr-review.md`, "Opening a PR"), sending the agent
 * nothing, in the review pane on desktop, on the review page on phones. A PR not open in the
 * conversation is opened (fetched and pinned by the server) while its tab shows it loading; when
 * that fails the tab goes and a toast says why.
 */
export function useOpenPr(): (number: number) => void {
  const agentId = useConversation((s) => s.agentId);
  const store = useConversationStore();
  const registry = useLiveRegistry();
  const show = useShowReviewTab();
  return useCallback(
    async (number: number) => {
      const review = useReviewStore.getState();
      const file = store.getState().agent.sessionFile;
      const prs = prsOf(registry.live.getState(), file);
      const open =
        prs.some((pr) => pr.number === number) || (review.opening[agentId] ?? []).includes(number);
      if (!open) review.addOpening(agentId, [number]);
      show(prTab(number));
      if (open) return;
      try {
        const pr = await openPr(agentId, number);
        // The server opened it in the agent's session of the moment: the one clicked in, unless
        // the agent moved since, in which case its frame lists it.
        if (file !== undefined && store.getState().agent.sessionFile === file) {
          registry.addPr(file, pr);
        }
      } catch (error) {
        toast.error(`Couldn't open #${number}: ${errorMessage(error)}`);
      } finally {
        useReviewStore.getState().removeOpening(agentId, [number]);
      }
    },
    [agentId, registry, show, store],
  );
}

/**
 * Opens the tabs of the PRs a sent message names (`#<number>`, each once, in order), sending the
 * agent nothing: each shows loading until it opens, and the open route runs for each in turn, a
 * PR already open included. On desktop the review pane shows the last one's tab right away, or
 * the last one that opened if it doesn't. Failures are silent, dropping the tab: the message went
 * to the agent as typed. A number that isn't a PR is skipped; any other failure (no GitHub
 * `origin`, `gh` logged out, the network) would fail the remaining numbers too, so it ends the
 * opens. The server opens each PR in the agent's session of the moment, so once the agent moves
 * to another session than `sessionFile`, the one the message went to, the remaining opens and the
 * fallback are dropped.
 */
export function useOpenSentPrs(): (
  sessionFile: string | undefined,
  numbers: readonly number[],
) => Promise<void> {
  const agentId = useConversation((s) => s.agentId);
  const store = useConversationStore();
  const registry = useLiveRegistry();
  const desktop = useIsDesktop();
  return useCallback(
    async (sessionFile: string | undefined, numbers: readonly number[]) => {
      const last = numbers.at(-1);
      if (last === undefined) return;
      const moved = () => store.getState().agent.sessionFile !== sessionFile;
      const settle = (settled: readonly number[]) =>
        useReviewStore.getState().removeOpening(agentId, settled);
      useReviewStore.getState().addOpening(agentId, numbers);
      if (desktop) useReviewStore.getState().openPane(agentId, prTab(last));
      let opened: number | undefined;
      for (const [i, number] of numbers.entries()) {
        if (moved()) return settle(numbers.slice(i));
        try {
          const pr = await openPr(agentId, number);
          if (sessionFile !== undefined && !moved()) registry.addPr(sessionFile, pr);
          opened = number;
          settle([number]);
        } catch (error) {
          const notAPr = isApiRequestError(error, "pr_not_found");
          settle(notAPr ? [number] : numbers.slice(i));
          if (!notAPr) break;
        }
      }
      if (moved()) return;
      const review = useReviewStore.getState();
      // The last PR didn't open: show the last one that did, unless another tab was picked since.
      if (
        desktop &&
        opened !== undefined &&
        opened !== last &&
        review.reviews[agentId]?.tab === prTab(last)
      ) {
        review.setTab(agentId, prTab(opened));
      }
    },
    [agentId, desktop, registry, store],
  );
}
