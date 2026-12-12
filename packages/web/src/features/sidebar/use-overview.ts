import { useMemo } from "react";
import { useLive } from "@/store/context";
import { folderOf, overviewGroups, type SidebarFolder, type SidebarGroup } from "./sidebar-model";

/** The overview's groups (`overviewGroups`, one grouping shared by every surface). */
export function useOverviewGroups(): SidebarGroup[] {
  return useLive(overviewGroups);
}

/** The folder at `cwd` in the overview (`folderOf`); `undefined` while no group holds it. */
export function useFolder(cwd: string): SidebarFolder | undefined {
  const groups = useOverviewGroups();
  return useMemo(() => folderOf(groups, cwd), [groups, cwd]);
}
