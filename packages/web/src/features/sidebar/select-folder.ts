import { useMatch, useNavigate, useParams } from "@tanstack/react-router";
import { useOpenAgent } from "@/features/catalog/use-open-agent";
import { useOpenConversation } from "@/features/conversation/conversation-tabs";
import { isLive } from "@/lib/agents";
import { useLive } from "@/store/context";
import type { SidebarFolder } from "./sidebar-model";

/**
 * The folder on screen: the route's agent's cwd on `/agents/$agentId` (none once the agent is
 * gone), the `cwd` of `/folder`, none elsewhere.
 */
export function useCurrentFolder(): string | undefined {
  const agentId = useParams({ strict: false }).agentId;
  const agentCwd = useLive((s) => (agentId === undefined ? undefined : s.agents[agentId]?.cwd));
  const folderCwd = useMatch({ from: "/folder", shouldThrow: false })?.search.cwd;
  return agentId === undefined ? folderCwd : agentCwd;
}

/**
 * Selecting a sidebar folder: its latest-active conversation opens by kind
 * (`useOpenConversation`), and a folder on disk without conversations gets a new one
 * (`POST /api/agents { cwd }`). A missing folder opens only a live latest-active conversation,
 * else shows on `/folder`. Selecting the current folder changes nothing. `pending` is the folder
 * whose request runs (a restart or resume started anywhere, or a new conversation started here);
 * `busy` while any does.
 */
export function useSelectFolder() {
  const current = useCurrentFolder();
  const navigate = useNavigate();
  const conversation = useOpenConversation();
  const start = useOpenAgent();
  const select = (folder: Pick<SidebarFolder, "cwd" | "missing" | "rows">) => {
    if (folder.cwd === current) return;
    const latest = folder.rows[0];
    if (folder.missing && (latest?.agent === undefined || !isLive(latest.agent))) {
      void navigate({ to: "/folder", search: { cwd: folder.cwd } });
    } else if (latest !== undefined) conversation.open(latest);
    else start.mutate({ cwd: folder.cwd });
  };
  const pending =
    conversation.pending?.cwd ??
    (start.isPending && start.variables && "cwd" in start.variables
      ? start.variables.cwd
      : undefined);
  return { select, current, pending, busy: pending !== undefined };
}
