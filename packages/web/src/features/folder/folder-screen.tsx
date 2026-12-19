import { useLocation } from "@tanstack/react-router";
import { LoaderIcon, SquarePenIcon } from "lucide-react";
import { useMemo, useState } from "react";
import { RoundButton } from "@/components/round-button";
import { useOpenAgent } from "@/features/catalog/use-open-agent";
import {
  canStartIn,
  folderInfo,
  type SidebarFolder,
  sameFolderInfo,
} from "@/features/sidebar/sidebar-model";
import { useFolder } from "@/features/sidebar/use-overview";
import { baseName } from "@/lib/content";
import { ScreenShell } from "@/routes/placeholder";

/**
 * The folder at `cwd`, still known by its kind and label, without rows, once the overview drops
 * it: deleting a folder's last conversation removes its group, yet a missing folder stays gone
 * and a container keeps refusing new conversations. The overview usually drops the group before
 * the deletion lands here, so the deletion passes the folder it left in the history state.
 */
function useLastKnownFolder(cwd: string): SidebarFolder | undefined {
  const folder = useFolder(cwd);
  const left = useLocation({ select: (location) => location.state.folder });
  const [known, setKnown] = useState<SidebarFolder>();
  if (
    folder !== undefined &&
    (known === undefined || !sameFolderInfo(folderInfo(folder), folderInfo(known)))
  ) {
    setKnown(folder);
  }
  const last = [known, left].find((candidate) => candidate?.cwd === cwd);
  const emptied = useMemo(() => (last === undefined ? undefined : { ...last, rows: [] }), [last]);
  return folder ?? emptied;
}

/**
 * `/folder?cwd=`: a folder with no conversation open, for a missing folder, a container's legacy
 * conversations, or after deleting the conversation on screen. On desktop a panel headed by the
 * folder's label and New conversation (for a folder on disk that isn't a container, never for one
 * the overview hasn't shown); the sidebar lists its conversations. On phones the phone header,
 * back to the inbox (`ScreenShell`). The body is one muted line. Nothing starts pi on arrival.
 */
export function FolderScreen({ cwd }: { cwd: string }) {
  const folder = useLastKnownFolder(cwd);
  const start = useOpenAgent();
  const label = folder?.label ?? baseName(cwd);
  const line =
    folder?.kind === "container"
      ? "Conversations start in a checkout: main or a linked worktree."
      : folder?.missing
        ? "This folder is gone from disk."
        : `No conversation open in ${label}`;
  return (
    <ScreenShell
      title={label}
      actions={
        canStartIn(folder) && (
          <RoundButton
            aria-label={`New conversation in ${folder.label}`}
            title="New conversation"
            disabled={start.isPending}
            onClick={() => start.mutate({ cwd: folder.cwd })}
          >
            {start.isPending ? <LoaderIcon className="animate-spin" /> : <SquarePenIcon />}
          </RoundButton>
        )
      }
    >
      <div className="mx-auto flex w-full max-w-[46rem] flex-1 items-center justify-center px-4 lg:px-6">
        <p className="text-center text-sm text-muted-foreground">{line}</p>
      </div>
    </ScreenShell>
  );
}
