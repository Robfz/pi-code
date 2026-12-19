import type { AgentId, AgentInfo } from "@pi-code/protocol";
import { useQueryClient } from "@tanstack/react-query";
import { useRouter } from "@tanstack/react-router";
import { LoaderIcon, XIcon } from "lucide-react";
import { createContext, type ReactNode, useContext, useMemo, useRef, useState } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { agentLayout, agentSession } from "@/features/catalog/listing-groups";
import {
  folderInfo,
  folderOf,
  overviewGroups,
  type SidebarFolder,
} from "@/features/sidebar/sidebar-model";
import { closeAgent, deleteSession, errorMessage } from "@/lib/api";
import { queryKeys } from "@/lib/query-client";
import { cn } from "@/lib/utils";
import { useLive, useLiveRegistry } from "@/store/context";

/** An agent's conversation (its current session file), or a session file no agent holds. */
export type SessionTarget = { agent: AgentInfo } | { file: string };

interface DeleteConversation {
  /** Asks "Delete {title}?", then deletes the target's conversation. */
  confirm(target: SessionTarget, title: string): void;
  /** The target's request is in flight. */
  pending(target: SessionTarget): boolean;
}

const DeleteConversationContext = createContext<DeleteConversation | null>(null);

const targetKey = (target: SessionTarget) => ("agent" in target ? target.agent.id : target.file);

/**
 * Owns the Delete dialog, mounted once in the shell so it outlives the `×` that opened it.
 * Deleting moves the session file to the Trash (the server stops the agents holding it); an agent
 * without a session file yet has nothing on disk and is closed. Deleting the conversation on
 * screen shows its folder with no tab selected (`/folder`), so no other conversation restarts or
 * resumes; a container left without conversations, on screen either way, gives way to `/`.
 * Failures are toasts.
 */
export function DeleteConversationProvider({ children }: { children: ReactNode }) {
  const registry = useLiveRegistry();
  const queryClient = useQueryClient();
  const router = useRouter();
  const inFlight = useRef(new Set<string>());
  const [pending, setPending] = useState<ReadonlySet<string>>(new Set());
  // The target outlives `open` so the title holds while the dialog fades out.
  const [open, setOpen] = useState(false);
  const [asked, setAsked] = useState<{ target: SessionTarget; title: string } | null>(null);

  const track = (key: string, running: boolean) => {
    if (running) inFlight.current.add(key);
    else inFlight.current.delete(key);
    setPending(new Set(inFlight.current));
  };

  // Changes with `pending` only: every `×` consumes it.
  const actions = useMemo<DeleteConversation>(
    () => ({
      confirm: (target, title) => {
        setAsked({ target, title });
        setOpen(true);
      },
      pending: (target) => pending.has(targetKey(target)),
    }),
    [pending],
  );

  const onScreen = (agentId: AgentId) =>
    router.state.matches.some(
      (match) => (match.params as { agentId?: string }).agentId === agentId,
    );

  /** The `cwd` of the folder `/folder` shows, when it is on screen. */
  const folderOnScreen = () =>
    router.state.matches.find((match) => match.routeId === "/folder")?.search.cwd;

  /** The target's folder, as the overview holds it now. */
  const folderOfTarget = (target: SessionTarget) => {
    const state = registry.live.getState();
    const cwd =
      "agent" in target
        ? target.agent.cwd
        : state.sessions.find((session) => session.file === target.file)?.cwd;
    return cwd === undefined ? undefined : folderOf(overviewGroups(state), cwd);
  };

  /** The folder's rows other than the target's, which the overview may still list. */
  const restOf = (cwd: string, target: SessionTarget) => {
    const id = "agent" in target ? target.agent.id : undefined;
    const file = "agent" in target ? target.agent.sessionFile : target.file;
    return (folderOf(overviewGroups(registry.live.getState()), cwd)?.rows ?? []).filter(
      (row) => row.key !== id && (file === undefined || row.sessionFile !== file),
    );
  };

  /**
   * Leaves the deleted conversation's screen: the conversation on screen for its folder, and an
   * emptied container, shown as the conversation or on `/folder`, for `/`. `left` is the target's
   * folder from before the deletion, which the overview may have dropped since.
   */
  const leave = async (target: SessionTarget, left: SidebarFolder | undefined) => {
    const agent = "agent" in target ? target.agent : undefined;
    const shown = agent !== undefined && onScreen(agent.id);
    const cwd = agent?.cwd ?? left?.cwd;
    if (cwd === undefined || (!shown && folderOnScreen() !== cwd)) return;
    const container =
      agent !== undefined
        ? agentLayout(agent, agentSession(agent, registry.live.getState().sessions))?.role ===
          "container"
        : left?.kind === "container";
    // The deleted conversation's entry gives way, so going back doesn't return to it.
    if (container && restOf(cwd, target).length === 0) {
      await router.navigate({ to: "/", replace: shown });
    } else if (shown) {
      await router.navigate({
        to: "/folder",
        search: { cwd },
        replace: true,
        ...(left && { state: { folder: folderInfo(left) } }),
      });
    }
  };

  async function remove(target: SessionTarget) {
    const key = targetKey(target);
    if (inFlight.current.has(key)) return;
    track(key, true);
    const left = folderOfTarget(target);
    try {
      const file = "agent" in target ? target.agent.sessionFile : target.file;
      if (file !== undefined) await deleteSession(file);
      // pi writes no session file before the first message: nothing to delete yet.
      else if ("agent" in target) await closeAgent(target.agent.id);
      await leave(target, left);
      if ("agent" in target) registry.drop(target.agent.id);
    } catch (error) {
      toast.error(errorMessage(error));
    } finally {
      track(key, false);
      // The catalog frame leaves out `ownedBy`.
      void queryClient.invalidateQueries({ queryKey: ["sessions"] });
      void queryClient.invalidateQueries({ queryKey: queryKeys.projects });
    }
  }

  const confirmed = () => {
    if (!open || !asked) return;
    setOpen(false);
    const { target } = asked;
    // Its session file may have changed while the dialog was open.
    void remove(
      "agent" in target
        ? { agent: registry.live.getState().agents[target.agent.id] ?? target.agent }
        : target,
    );
  };

  return (
    <DeleteConversationContext.Provider value={actions}>
      {children}
      <Dialog open={open} onOpenChange={setOpen}>
        <DialogContent showCloseButton={false}>
          <DialogHeader>
            <DialogTitle className="break-words">Delete {asked?.title}?</DialogTitle>
            <DialogDescription>
              It moves to the Trash, and pi stops if it's running.
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="outline" onClick={() => setOpen(false)}>
              Cancel
            </Button>
            <Button variant="destructive" onClick={confirmed}>
              Delete
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </DeleteConversationContext.Provider>
  );
}

export function useDeleteConversation(): DeleteConversation {
  const actions = useContext(DeleteConversationContext);
  if (actions === null) throw new Error("useDeleteConversation outside DeleteConversationProvider");
  return actions;
}

/**
 * A conversation's `×`: `agent`'s conversation, else that of the registry's agent holding `file`,
 * else the session `file`. Named "Delete {title}", with `({folder})` when given; off with a
 * spinner while its own request is in flight.
 */
export function DeleteButton({
  title,
  folder,
  agent,
  file,
  className,
}: {
  title: string;
  /** The row's folder label, to tell apart same-titled rows. */
  folder?: string | undefined;
  agent?: AgentInfo | undefined;
  file?: string | undefined;
  className?: string;
}) {
  const { confirm, pending } = useDeleteConversation();
  const owner = useLive((s) =>
    agent !== undefined || file === undefined
      ? undefined
      : Object.values(s.agents).find((a) => a.sessionFile === file),
  );
  const holder = agent ?? owner;
  const target: SessionTarget | undefined = holder
    ? { agent: holder }
    : file !== undefined
      ? { file }
      : undefined;
  if (target === undefined) return null;
  const busy = pending(target);
  return (
    <Button
      type="button"
      variant="ghost"
      size="icon-xs"
      className={cn("shrink-0 text-muted-foreground", className)}
      aria-label={`Delete ${title}${folder === undefined ? "" : ` (${folder})`}`}
      disabled={busy}
      onClick={() => confirm(target, title)}
    >
      {busy ? <LoaderIcon className="animate-spin" /> : <XIcon />}
    </Button>
  );
}
