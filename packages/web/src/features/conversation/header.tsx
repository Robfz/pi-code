import { Link } from "@tanstack/react-router";
import { PanelRightCloseIcon, PanelRightOpenIcon } from "lucide-react";
import type { ReactNode } from "react";
import { HomeBackButton } from "@/components/home-back-button";
import { Button } from "@/components/ui/button";
import { agentSession } from "@/features/catalog/listing-groups";
import { REVIEW_PANE_ID, useReview, useReviewStore } from "@/features/review/review-state";
import { conversationTitle, type SidebarFolder } from "@/features/sidebar/sidebar-model";
import { SidebarSheet } from "@/features/sidebar/sidebar-sheet";
import { useFolder } from "@/features/sidebar/use-overview";
import { useIsDesktop } from "@/lib/use-media-query";
import { useConversation, useLive } from "@/store/context";
import { selectSessionName } from "@/store/selectors";
import { ConversationTabs } from "./conversation-tabs";

/** The status-input dot on the side-pane toggle while the working tree has uncommitted changes. */
function DirtyDot() {
  return (
    <span
      aria-hidden
      data-testid="pane-dirty"
      className="absolute top-1.5 right-1.5 size-1.5 rounded-full bg-status-input"
    />
  );
}

/**
 * The side pane's one header button. Desktop: toggles the review pane, which opens on its tab
 * (`tabOf`); the pane's Close returns focus here. Phones: a link to the review page (`/diff`).
 * Dotted while the working tree has uncommitted changes.
 */
function PaneToggle({ agentId }: { agentId: string }) {
  const desktop = useIsDesktop();
  const open = useReview(agentId).paneOpen;
  const dirty = useConversation((s) => s.gitStatus?.dirty === true);
  const suffix = dirty ? ", uncommitted changes" : "";
  if (!desktop) {
    return (
      <Button variant="ghost" size="icon" className="relative shrink-0" asChild>
        <Link to="/agents/$agentId/diff" params={{ agentId }} aria-label={`Side pane${suffix}`}>
          <PanelRightOpenIcon />
          {dirty && <DirtyDot />}
        </Link>
      </Button>
    );
  }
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
 * One title-bar row (`titlebar`): Home and the conversations sheet below the desktop breakpoint,
 * the page's visually hidden heading, then the folder's tabs (`agentId` the current one) and
 * `trailing`. A plain folder has no tabs: the sidebar lists its conversations. `inert` while a
 * scoped sheet covers it.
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
  const desktop = useIsDesktop();
  return (
    <header
      inert={inert}
      className="titlebar box-content flex h-10 shrink-0 items-center gap-1 bg-chrome-main px-3 pt-[env(safe-area-inset-top)]"
    >
      <HomeBackButton />
      {!desktop && <SidebarSheet />}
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
 * The conversation's header: the tabs of its folder (none for a plain folder), then the
 * side-pane toggle. The title stays the page's heading, visually hidden.
 */
export function ConversationHeader({ inert }: { inert?: boolean }) {
  const agentId = useConversation((s) => s.agentId);
  // The overview tracks the agent's current session file; the store's copy is its snapshot's.
  const storeAgent = useConversation((s) => s.agent);
  const agent = useLive((s) => s.agents[agentId]) ?? storeAgent;
  const name = useConversation(selectSessionName);
  const session = useLive((s) => agentSession(agent, s.sessions));
  // Unknown until the overview lists the agent (its cwd is empty before the snapshot): no tabs.
  const folder = useFolder(agent.cwd);
  return (
    <TabsHeader
      folder={folder}
      agentId={agentId}
      title={conversationTitle(name, session)}
      inert={inert}
      trailing={<PaneToggle agentId={agentId} />}
    />
  );
}
