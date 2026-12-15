import type { PrAttachment, PrState } from "@pi-code/protocol";
import {
  GitMergeIcon,
  GitPullRequestClosedIcon,
  GitPullRequestIcon,
  type LucideIcon,
} from "lucide-react";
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

/** How a PR's state reads: its label, icon, and the theme's colour for it as text and as a tint. */
export const PR_STATE: Record<
  PrState,
  { label: string; icon: LucideIcon; text: string; tint: string }
> = {
  open: { label: "Open", icon: GitPullRequestIcon, text: "text-pr-open", tint: "bg-pr-open/12" },
  merged: {
    label: "Merged",
    icon: GitMergeIcon,
    text: "text-pr-merged",
    tint: "bg-pr-merged/12",
  },
  closed: {
    label: "Closed",
    icon: GitPullRequestClosedIcon,
    text: "text-pr-closed",
    tint: "bg-pr-closed/12",
  },
};

/** Whether the PR has pushes newer than the head its tab is pinned to. */
export function isOutdated(pr: PrAttachment): boolean {
  return pr.remoteHeadSha !== pr.headSha;
}
