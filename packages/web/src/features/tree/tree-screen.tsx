import { useNavigate } from "@tanstack/react-router";
import { useEffect } from "react";
import { PhoneBackButton, PhoneHeader, PhoneTitle, useGoBack } from "@/features/phone/phone-header";
import { useReviewStore } from "@/features/review/review-state";
import { useIsDesktop } from "@/lib/use-media-query";
import { useConversation } from "@/store/context";
import { TreeView } from "./tree-view";

/**
 * `/agents/$agentId/tree`: the tree view as a page on phones, under the phone header with a back
 * button to the conversation, where Go here also returns. On desktop the route opens the review
 * pane on its Tree tab instead.
 */
export function TreeScreen() {
  const agentId = useConversation((s) => s.agentId);
  const navigate = useNavigate();
  const desktop = useIsDesktop();
  const conversation = { to: "/agents/$agentId", params: { agentId } } as const;
  // Go here goes back rather than pushing, so the history doesn't keep this page above the
  // conversation.
  const { goBack } = useGoBack(conversation);

  useEffect(() => {
    if (!desktop) return;
    useReviewStore.getState().openPane(agentId, "tree");
    void navigate({ to: "/agents/$agentId", params: { agentId }, replace: true });
  }, [desktop, agentId, navigate]);

  if (desktop) return null;
  return (
    <div className="flex h-dvh w-full flex-col bg-canvas-page">
      <PhoneHeader>
        <PhoneBackButton fallback={conversation} label="Back to conversation" />
        <PhoneTitle title="Session tree" />
      </PhoneHeader>
      <div className="min-h-0 flex-1 overflow-x-hidden overflow-y-auto [scrollbar-gutter:stable]">
        <TreeView onMoved={goBack} />
      </div>
    </div>
  );
}
