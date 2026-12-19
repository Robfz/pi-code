import { useMatch, useNavigate } from "@tanstack/react-router";
import {
  GitCompareIcon,
  GitForkIcon,
  ListTreeIcon,
  PencilLineIcon,
  ShrinkIcon,
  SlidersHorizontalIcon,
  SquarePenIcon,
  Trash2Icon,
} from "lucide-react";
import type { ComponentType } from "react";
import { StopGlyph } from "@/components/stop-glyph";
import { useOpenAgent } from "@/features/catalog/use-open-agent";
import { useOpenChanges } from "@/features/review/open-reference";
import { useReviewStore } from "@/features/review/review-state";
import { useDeleteConversation } from "@/features/sessions/delete-conversation";
import { canStartIn } from "@/features/sidebar/sidebar-model";
import { useFolder } from "@/features/sidebar/use-overview";
import { useIsDesktop } from "@/lib/use-media-query";
import { useConversation } from "@/store/context";
import { selectIsRunning } from "@/store/selectors";
import { type ActionSheet, useConversationUi } from "./conversation-ui";
import { useConversationAgent, useConversationTitle } from "./use-conversation-agent";
import { useStopRun } from "./use-stop-run";

export type SessionMenuItemId =
  | "review"
  | "tree"
  | "fork"
  | "rename"
  | "compact"
  | "new"
  | "settings"
  | "delete"
  | "stop";

export interface SessionMenuItem {
  id: SessionMenuItemId;
  label: string;
  /** Sized by the renderer's `className`; aria-hidden. */
  icon: ComponentType<{ className?: string }>;
  /** Goes to another page (the phone sheet's ›); on desktop Review changes and Session tree
   *  open the review pane instead. */
  navigates?: boolean;
  /** Destructive, in the error colour; the desktop menu sets it apart. */
  danger?: boolean;
  disabled?: boolean;
  /** The existing shortcut, as labelled. */
  shortcut?: string;
  run(): void;
}

/**
 * The conversation's session actions, shared by the phone's session sheet and the desktop
 * header's ⋮ menu (`docs/design/03-web-client.md`, "Session sheet"): Review changes, Session tree,
 * Fork, Rename, Compact, New conversation in this folder, Settings and Delete conversation, then
 * Stop run (`stop`) while the run is active. Review changes and Session tree open the review pane
 * on desktop and their pages on phones; from the phone review page the tree page is marked
 * `aboveReview`, so its back and Go here skip the review page under it.
 */
export function useSessionMenuItems(): { items: SessionMenuItem[]; stop?: SessionMenuItem } {
  const navigate = useNavigate();
  const desktop = useIsDesktop();
  const agentId = useConversation((s) => s.agentId);
  const conversation = useConversationAgent();
  const { agent } = conversation;
  const title = useConversationTitle(conversation.session);
  const ready = useConversation((s) => s.hydrated && s.agent.status === "ready");
  const running = useConversation(selectIsRunning);
  const folder = useFolder(agent.cwd);
  const openSheet = useConversationUi((s) => s.openSheet);
  const openChanges = useOpenChanges();
  const onReviewPage =
    useMatch({ from: "/agents/$agentId/diff", shouldThrow: false }) !== undefined;
  const start = useOpenAgent();
  const { confirm } = useDeleteConversation();
  const { stop, stopping } = useStopRun();

  const sheet = (kind: ActionSheet) => () => openSheet(agentId, kind);
  const items: SessionMenuItem[] = [
    {
      id: "review",
      label: "Review changes",
      icon: GitCompareIcon,
      navigates: true,
      run: openChanges,
    },
    {
      id: "tree",
      label: "Session tree",
      icon: ListTreeIcon,
      navigates: true,
      run: () => {
        if (desktop) useReviewStore.getState().openPane(agentId, "tree");
        else {
          void navigate({
            to: "/agents/$agentId/tree",
            params: { agentId },
            ...(onReviewPage && { state: { aboveReview: true } }),
          });
        }
      },
    },
    { id: "fork", label: "Fork", icon: GitForkIcon, disabled: !ready, run: sheet("fork") },
    { id: "rename", label: "Rename", icon: PencilLineIcon, disabled: !ready, run: sheet("rename") },
    { id: "compact", label: "Compact", icon: ShrinkIcon, disabled: !ready, run: sheet("compact") },
    {
      id: "new",
      label: "New conversation in this folder",
      icon: SquarePenIcon,
      disabled: !canStartIn(folder) || start.isPending,
      run: () => {
        if (canStartIn(folder)) start.mutate({ cwd: folder.cwd });
      },
    },
    {
      id: "settings",
      label: "Settings",
      icon: SlidersHorizontalIcon,
      navigates: true,
      run: () => void navigate({ to: "/settings" }),
    },
    {
      id: "delete",
      label: "Delete conversation",
      icon: Trash2Icon,
      danger: true,
      run: () => confirm({ agent }, title),
    },
  ];
  if (!running) return { items };
  return {
    items,
    stop: {
      id: "stop",
      label: "Stop run",
      icon: StopGlyph,
      danger: true,
      disabled: stopping,
      shortcut: "Esc",
      run: () => void stop(),
    },
  };
}
