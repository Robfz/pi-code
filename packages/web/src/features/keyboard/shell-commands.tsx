import { useNavigate, useParams } from "@tanstack/react-router";
import { useState } from "react";
import { ProjectPicker } from "@/features/catalog/project-picker";
import { useOpenConversation } from "@/features/conversation/conversation-tabs";
import { usePrReview } from "@/features/pr-review/pr-review-dialog";
import { useCurrentFolder } from "@/features/sidebar/select-folder";
import {
  activeRows,
  folderTabs,
  overviewGroups,
  rowOpenable,
} from "@/features/sidebar/sidebar-model";
import { useLiveRegistry } from "@/store/context";
import { useCommand } from "./keyboard-provider";

/**
 * The conversation commands, on every route whether or not the sidebar is mounted: new
 * conversation opens the project picker in place; review PR opens the dialog `PrReviewProvider`
 * hosts; previous and next step through the current folder's tabs that open (`folderTabs`),
 * opening them by kind, which may restart or resume one; go-to opens a position of the Active
 * list (`activeRows`), live agents only.
 */
export function ShellCommands() {
  const { live } = useLiveRegistry();
  const currentId = useParams({ strict: false }).agentId;
  const folder = useCurrentFolder();
  const navigate = useNavigate();
  const conversation = useOpenConversation();
  const [pickerOpen, setPickerOpen] = useState(false);
  const { openPrReview } = usePrReview();

  /** From outside the tabs (`/folder`), as if stepping in from beyond their ends. */
  const step = (by: 1 | -1) => {
    if (folder === undefined) return;
    // Built when a command runs, so the overview's updates don't re-render this.
    const tabs = folderTabs(overviewGroups(live.getState()), folder).filter(rowOpenable);
    if (tabs.length === 0) return;
    const index = tabs.findIndex((row) => row.agent !== undefined && row.agent.id === currentId);
    const from = index === -1 ? (by === 1 ? -1 : tabs.length) : index;
    const next = tabs[(from + by + tabs.length) % tabs.length];
    // Wrapping back onto the current tab (the only one that opens) would restart it if exited.
    if (next !== undefined && next !== tabs[index]) conversation.open(next);
  };
  const goTo = (position: number) => {
    const row = activeRows(overviewGroups(live.getState()))[position - 1];
    if (row) void navigate({ to: "/agents/$agentId", params: { agentId: row.agent.id } });
  };

  useCommand("conversation.new", () => setPickerOpen(true));
  useCommand("pr.review", openPrReview);
  useCommand("conversation.previous", () => step(-1));
  useCommand("conversation.next", () => step(1));
  useCommand("conversation.goTo", goTo);

  return <ProjectPicker open={pickerOpen} onOpenChange={setPickerOpen} />;
}
