import type { PrAttachment } from "@pi-code/protocol";
import { useConversation, useLive } from "@/store/context";
import type { LiveOverview } from "@/store/live-registry";

const NO_PRS: PrAttachment[] = [];

/** A conversation's open PRs by its session file, in tab order (`docs/design/10-pr-review.md`). */
export function prsOf(state: Pick<LiveOverview, "prs">, file: string | undefined): PrAttachment[] {
  return (file === undefined ? undefined : state.prs[file]) ?? NO_PRS;
}

/** The current conversation's open PRs, in tab order. */
export function useConversationPrs(): PrAttachment[] {
  const file = useConversation((s) => s.agent.sessionFile);
  return useLive((s) => prsOf(s, file));
}

/** Whether the PR has pushes newer than the head its tab is pinned to. */
export function isOutdated(pr: PrAttachment): boolean {
  return pr.remoteHeadSha !== pr.headSha;
}
