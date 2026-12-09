import { createContext, useContext } from "react";
import { useIsDesktop } from "@/lib/use-media-query";

/** Whether the docked sidebar is open, as `AppShell` holds it; open outside the shell. */
export const SidebarOpenContext = createContext(true);

/**
 * On desktop with the sidebar collapsed to its rail, the conversation header shows the tabs
 * (`tabRows`) and the conversation commands follow their order.
 */
export function useConversationTabsShown(): boolean {
  const desktop = useIsDesktop();
  const open = useContext(SidebarOpenContext);
  return desktop && !open;
}
