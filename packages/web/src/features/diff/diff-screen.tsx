/**
 * `/agents/$agentId/diff`: the review panel as a page on phones (`docs/design/07-code-review.md`,
 * "Phone page"), under the phone header: back to the conversation, "Changes" with the Changes
 * tab's totals, and ⋮ for the session sheet. Adding a reference goes back to the conversation, as
 * the back button does. On desktop the route opens the conversation's review pane instead.
 */

import { useNavigate, useParams } from "@tanstack/react-router";
import { useEffect } from "react";
import { ActionSheets } from "@/features/conversation/action-sheets";
import { PhoneBackButton, PhoneHeader, PhoneTitle, useGoBack } from "@/features/phone/phone-header";
import { useSessionMenu } from "@/features/phone/session-sheet";
import { sumCounts, useChangesDiff } from "@/features/review/changes-view";
import { useConversationPrs } from "@/features/review/pr";
import { ReviewPanel } from "@/features/review/review-panel";
import {
  DEFAULT_REVIEW,
  pageTabs,
  paneTabs,
  tabOf,
  useOpeningPrs,
  useReviewStore,
} from "@/features/review/review-state";
import { useIsDesktop } from "@/lib/use-media-query";

/**
 * The Changes tab's `+a −d` once its diff has files, a zero side left out, read from what the
 * tab fetched.
 */
function ChangesTotals({ agentId }: { agentId: string }) {
  const { entries } = useChangesDiff(agentId, { fetch: false });
  if (!entries || entries.length === 0) return null;
  const { additions, deletions } = sumCounts(entries);
  return (
    <span className="flex gap-1 font-mono text-micro font-medium tabular-nums">
      {additions > 0 && <span className="text-diff-add-text">+{additions}</span>}{" "}
      {deletions > 0 && <span className="text-diff-del-text">−{deletions}</span>}
    </span>
  );
}

/**
 * The page's tabs as a segmented control under the header (mockup screen F), the view on a panel
 * with rounded top corners.
 */
const SEGMENTED = {
  tabList: "no-scrollbar mr-auto gap-0.5 rounded-full bg-chip p-1",
  tab: "h-8 rounded-full px-3 text-meta font-normal text-muted-foreground hover:bg-transparent aria-selected:bg-popover aria-selected:text-foreground aria-selected:shadow-[0_1px_3px_oklch(0_0_0/0.18)]",
  prTab:
    "h-8 rounded-full text-muted-foreground data-[selected=true]:bg-popover data-[selected=true]:shadow-[0_1px_3px_oklch(0_0_0/0.18)]",
  panel: "rounded-t-24 bg-background pt-2",
};

export function DiffScreen() {
  const { agentId = "" } = useParams({ strict: false }) as { agentId?: string };
  const navigate = useNavigate();
  const desktop = useIsDesktop();
  const prs = useConversationPrs();
  const opening = useOpeningPrs(agentId);
  const menu = useSessionMenu();
  const conversation = { to: "/agents/$agentId", params: { agentId } } as const;
  const { goBack: backToConversation } = useGoBack(conversation);

  useEffect(() => {
    if (!desktop) return;
    const review = useReviewStore.getState();
    const entry = review.reviews[agentId] ?? DEFAULT_REVIEW;
    // The tab the page would show: the pane's own, or Changes in place of Tree.
    review.openPane(
      agentId,
      tabOf(entry, paneTabs(prs, opening)) === "tree" ? "changes" : undefined,
    );
    void navigate({ to: "/agents/$agentId", params: { agentId }, replace: true });
  }, [desktop, agentId, navigate, opening, prs]);

  if (desktop) return null;
  return (
    <>
      <ReviewPanel
        agentId={agentId}
        tabs={pageTabs(prs, opening)}
        className="h-dvh w-full overflow-clip bg-canvas-page"
        header={(controls) => (
          <>
            <PhoneHeader>
              <PhoneBackButton fallback={conversation} label="Back to conversation" />
              <PhoneTitle title="Changes" subtitle={<ChangesTotals agentId={agentId} />} />
              {menu.button}
            </PhoneHeader>
            <div className="flex shrink-0 items-center gap-1 px-4 pb-3">{controls}</div>
          </>
        )}
        classNames={SEGMENTED}
        onAdded={backToConversation}
      />
      {menu.sheet}
      <ActionSheets />
    </>
  );
}
