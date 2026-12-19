import { PanelRightCloseIcon, PanelRightOpenIcon } from "lucide-react";
import type { ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { REVIEW_PANE_ID, useReview, useReviewStore } from "@/features/review/review-state";
import type { SidebarFolder } from "@/features/sidebar/sidebar-model";
import { useFolder } from "@/features/sidebar/use-overview";
import { useConversation } from "@/store/context";
import { ConversationTabs } from "./conversation-tabs";
import { useConversationAgent, useConversationTitle } from "./use-conversation-agent";

/** The muted dot on the side-pane toggle while the working tree has uncommitted changes. */
function DirtyDot() {
  return (
    <span
      aria-hidden
      data-testid="pane-dirty"
      className="absolute top-1.5 right-1.5 size-1.5 rounded-full bg-muted-foreground"
    />
  );
}

/**
 * The side pane's one header button: toggles the review pane, which opens on its tab (`tabOf`);
 * the pane's Close returns focus here. Dotted while the working tree has uncommitted changes.
 */
function PaneToggle({ agentId }: { agentId: string }) {
  const open = useReview(agentId).paneOpen;
  const dirty = useConversation((s) => s.gitStatus?.dirty === true);
  const suffix = dirty ? ", uncommitted changes" : "";
  return (
    <Button
      variant="ghost"
      size="icon"
      className="relative ml-auto shrink-0"
      aria-label={`Toggle side pane${suffix}`}
      aria-expanded={open}
      aria-controls={REVIEW_PANE_ID}
      onClick={() => useReviewStore.getState().togglePane(agentId)}
    >
      {open ? <PanelRightCloseIcon /> : <PanelRightOpenIcon />}
      {dirty && <DirtyDot />}
    </Button>
  );
}

/**
 * One desktop title-bar row (`titlebar`): the page's visually hidden heading, then the folder's
 * tabs (`agentId` the current one) and `trailing`. A plain folder has no tabs: the sidebar lists
 * its conversations. `inert` while a scoped sheet covers it.
 */
export function TabsHeader({
  folder,
  agentId,
  title,
  inert,
  trailing,
}: {
  folder: SidebarFolder | undefined;
  agentId?: string | undefined;
  title: string;
  inert?: boolean | undefined;
  trailing?: ReactNode;
}) {
  return (
    <header
      inert={inert}
      className="titlebar box-content flex h-10 shrink-0 items-center gap-1 bg-chrome-main px-3 pt-[env(safe-area-inset-top)]"
    >
      <h1 className="sr-only">{title}</h1>
      {folder?.kind === "folder" ? (
        <div className="flex-1" />
      ) : (
        <ConversationTabs folder={folder} agentId={agentId} />
      )}
      {trailing}
    </header>
  );
}

/**
 * The conversation's desktop header: the tabs of its folder (none for a plain folder), then the
 * side-pane toggle. The title stays the page's heading, visually hidden. Phones have
 * `PhoneConversationHeader` instead.
 */
export function ConversationHeader({ inert }: { inert?: boolean }) {
  const agentId = useConversation((s) => s.agentId);
  const { agent, session } = useConversationAgent();
  const title = useConversationTitle(session);
  // Unknown until the overview lists the agent (its cwd is empty before the snapshot): no tabs.
  const folder = useFolder(agent.cwd);
  return (
    <TabsHeader
      folder={folder}
      agentId={agentId}
      title={title}
      inert={inert}
      trailing={<PaneToggle agentId={agentId} />}
    />
  );
}
