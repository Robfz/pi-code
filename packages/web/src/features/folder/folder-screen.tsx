import { useLocation } from "@tanstack/react-router";
import { useMemo, useState } from "react";
import { TabsHeader } from "@/features/conversation/header";
import { PhoneBackButton, PhoneHeader, PhoneTitle } from "@/features/phone/phone-header";
import { folderInfo, type SidebarFolder, sameFolderInfo } from "@/features/sidebar/sidebar-model";
import { useFolder } from "@/features/sidebar/use-overview";
import { baseName } from "@/lib/content";
import { useIsDesktop } from "@/lib/use-media-query";
import { cn } from "@/lib/utils";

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
 * conversations, or after deleting the conversation on screen. The header holds the folder's tabs
 * ("+" where the strip offers it, never for a folder the overview hasn't shown), except for a
 * plain folder, whose conversations the sidebar lists; on phones it is the phone header, back to
 * the inbox. The body is one muted line. Nothing starts pi on arrival.
 */
export function FolderScreen({ cwd }: { cwd: string }) {
  const desktop = useIsDesktop();
  const folder = useLastKnownFolder(cwd);
  const label = folder?.label ?? baseName(cwd);
  const line =
    folder?.kind === "container"
      ? "Conversations start in a checkout: main or a linked worktree."
      : folder?.missing
        ? "This folder is gone from disk."
        : `No conversation open in ${label}`;
  return (
    <div className={cn("flex h-dvh min-w-0 flex-col", !desktop && "bg-canvas-page")}>
      {desktop ? (
        <TabsHeader folder={folder} title={label} />
      ) : (
        <PhoneHeader>
          <PhoneBackButton fallback={{ to: "/" }} />
          <PhoneTitle title={label} />
        </PhoneHeader>
      )}
      <div className="mx-auto flex w-full max-w-[46rem] flex-1 items-center justify-center px-4 lg:px-6">
        <p className="text-center text-sm text-muted-foreground">{line}</p>
      </div>
    </div>
  );
}
