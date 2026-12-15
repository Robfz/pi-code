/**
 * The desktop review pane (`docs/design/07-code-review.md`, "Desktop pane"): the review panel with
 * every tab, Tree and the PRs' included, beside the conversation, with a Close button. The
 * conversation header's side-pane toggle opens and closes it. A side region (`surface-side`);
 * `data-region` lets the Changes tab's sticky file headers match it, as on the phone page they
 * match the page.
 */

import { XIcon } from "lucide-react";
import { Button } from "@/components/ui/button";
import { useConversationPrs } from "./pr";
import { ReviewPanel } from "./review-panel";
import { paneTabs, REVIEW_PANE_ID, useOpeningPrs, useReviewStore } from "./review-state";

export function ReviewPane({ agentId }: { agentId: string }) {
  const tabs = paneTabs(useConversationPrs(), useOpeningPrs(agentId));
  const close = () => {
    useReviewStore.getState().togglePane(agentId);
    // The Close button unmounts; focus moves to the header's side-pane toggle, which reopens it.
    document.querySelector<HTMLElement>(`[aria-controls="${REVIEW_PANE_ID}"]`)?.focus();
  };
  return (
    <aside
      id={REVIEW_PANE_ID}
      aria-label="Review"
      data-region="side"
      className="flex h-dvh min-w-0 flex-1 flex-col border-l bg-surface-side"
    >
      <ReviewPanel
        agentId={agentId}
        tabs={tabs}
        className="min-h-0 flex-1"
        trailing={
          <Button variant="ghost" size="icon" aria-label="Close pane" onClick={close}>
            <XIcon />
          </Button>
        }
      />
    </aside>
  );
}
