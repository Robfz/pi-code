import { useNavigate, useParams } from "@tanstack/react-router";
import { useState } from "react";
import { useOpenConversation } from "@/features/catalog/open-conversation";
import { ProjectPicker } from "@/features/catalog/project-picker";
import { useCurrentFolder } from "@/features/sidebar/select-folder";
import {
  activeRows,
  folderOf,
  overviewGroups,
  rowOpenable,
} from "@/features/sidebar/sidebar-model";
import { useLiveRegistry } from "@/store/context";
import { useCommand } from "./keyboard-provider";

/**
 * The conversation commands, on every route whether or not the sidebar is mounted: new
 * conversation opens the project picker in place; previous and next step through the current
 * folder's conversations that open, in the sidebar's order (`folderOf`'s rows, the latest-active
 * first), opening them by kind, which may restart or resume one; go-to opens a position of the
 * live conversations (`activeRows`, the collapsed strip's numbers), live agents only.
 */
export function ShellCommands() {
  const { live } = useLiveRegistry();
  const currentId = useParams({ strict: false }).agentId;
  const folder = useCurrentFolder();
  const navigate = useNavigate();
  const conversation = useOpenConversation();
  const [pickerOpen, setPickerOpen] = useState(false);

  /** From outside the folder's rows (`/folder`), as if stepping in from beyond their ends. */
  const step = (by: 1 | -1) => {
    if (folder === undefined) return;
    // Built when a command runs, so the overview's updates don't re-render this.
    const rows = (folderOf(overviewGroups(live.getState()), folder)?.rows ?? []).filter(
      rowOpenable,
    );
    if (rows.length === 0) return;
    const index = rows.findIndex((row) => row.agent !== undefined && row.agent.id === currentId);
    const from = index === -1 ? (by === 1 ? -1 : rows.length) : index;
    const next = rows[(from + by + rows.length) % rows.length];
    // Wrapping back onto the current row (the only one that opens) would restart it if exited.
    if (next !== undefined && next !== rows[index]) conversation.open(next);
  };
  const goTo = (position: number) => {
    const row = activeRows(overviewGroups(live.getState()))[position - 1];
    if (row) void navigate({ to: "/agents/$agentId", params: { agentId: row.agent.id } });
  };

  useCommand("conversation.new", () => setPickerOpen(true));
  useCommand("conversation.previous", () => step(-1));
  useCommand("conversation.next", () => step(1));
  useCommand("conversation.goTo", goTo);

  return <ProjectPicker open={pickerOpen} onOpenChange={setPickerOpen} />;
}
