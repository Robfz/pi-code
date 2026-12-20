/**
 * The desktop review pane (`docs/design/07-code-review.md`, "Desktop pane"; mockup screen E): a
 * panel beside the main one, `--pane-width` wide (`shellStyle`: as wide as the main panel beside the
 * docked sidebar, wider by the freed width beside the strip), with the review panel's every tab
 * (Tree and the PRs' included) as a segmented control in its 60px header, level with the conversation header, then the text size, Refresh and Close. The
 * conversation header's Review toggle opens and closes it.
 */

import { XIcon } from "lucide-react";
import { RoundButton } from "@/components/round-button";
import { DesktopPanel, PanelHeader } from "@/features/desktop/desktop-panel";
import { useConversationPrs } from "./pr";
import { ReviewPanel, SEGMENTED_TABS } from "./review-panel";
import { paneTabs, REVIEW_PANE_ID, useOpeningPrs, useReviewStore } from "./review-state";

export function ReviewPane({ agentId }: { agentId: string }) {
  const tabs = paneTabs(useConversationPrs(), useOpeningPrs(agentId));
  const close = () => {
    useReviewStore.getState().togglePane(agentId);
    // The Close button unmounts; focus moves to the header's Review toggle, which reopens it.
    document.querySelector<HTMLElement>(`[aria-controls="${REVIEW_PANE_ID}"]`)?.focus();
  };
  return (
    <DesktopPanel
      id={REVIEW_PANE_ID}
      aria-label="Review"
      role="complementary"
      // Under Window Controls Overlay, the pane's distance from the window's edges.
      className="w-(--pane-width) flex-none [--titlebar-left:calc(100vw-var(--pane-width)-var(--panel-gap))] [--titlebar-right:var(--panel-gap)]"
    >
      <ReviewPanel
        agentId={agentId}
        tabs={tabs}
        className="min-h-0 flex-1"
        header={(controls) => <PanelHeader className="gap-1">{controls}</PanelHeader>}
        classNames={SEGMENTED_TABS}
        trailing={
          <RoundButton quiet aria-label="Close pane" title="Close" onClick={close}>
            <XIcon />
          </RoundButton>
        }
      />
    </DesktopPanel>
  );
}
