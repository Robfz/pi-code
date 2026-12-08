/**
 * The desktop review pane (`docs/design/07-code-review.md`, "Desktop pane"): the review panel with
 * every tab, Tree included, beside the conversation, with a Close button. A side region
 * (`surface-side`); `data-region` lets the Changes tab's sticky file headers match it, as on the
 * phone page they match the page.
 */

import { XIcon } from "lucide-react";
import { Button } from "@/components/ui/button";
import { useConversationPr } from "./pr";
import { ReviewPanel } from "./review-panel";
import { paneTabs, tabOf, useReview, useReviewStore } from "./review-state";

export function ReviewPane({ agentId }: { agentId: string }) {
  const tabs = paneTabs(useConversationPr() !== undefined);
  const tab = tabOf(useReview(agentId), tabs);
  const close = () => {
    useReviewStore.getState().togglePane(agentId);
    // The Close button unmounts; focus moves to the rail button that reopens this tab.
    document.querySelector<HTMLElement>(`[data-rail-tab="${tab}"]`)?.focus();
  };
  return (
    <aside
      aria-label="Review"
      data-region="side"
      className="flex h-dvh min-w-0 flex-[var(--pane-share)_1_0%] flex-col border-l bg-surface-side"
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
