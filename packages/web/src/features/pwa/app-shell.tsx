import { PanelLeftCloseIcon, PanelLeftOpenIcon } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import {
  KeyboardProvider,
  ShortcutsButton,
  useCommand,
} from "@/features/keyboard/keyboard-provider";
import { ShellCommands } from "@/features/keyboard/shell-commands";
import { DeleteConversationProvider } from "@/features/sessions/delete-conversation";
import { Sidebar } from "@/features/sidebar/sidebar";
import { SidebarStrip } from "@/features/sidebar/sidebar-strip";
import { WorktreeActionsProvider } from "@/features/worktrees/worktree-actions";
import { useIsDesktop } from "@/lib/use-media-query";
import { cn } from "@/lib/utils";
import { useBadgeSync } from "./badge";
import { useLaunchQueue } from "./launch-queue";
import { OfflineBanner } from "./offline-banner";
import { useServiceWorkerMessages } from "./sw-messages";

const SIDEBAR_ID = "app-sidebar";

/** Registers `sidebar.toggle` under `KeyboardProvider`, which `AppShell` renders below its state. */
function SidebarCommand({ onToggle }: { onToggle(): void }) {
  useCommand("sidebar.toggle", onToggle);
  return null;
}

/**
 * Root layout: offline banner, badge sync, service-worker messages and launch-queue routing around
 * every screen. On desktop (≥1024px) the sidebar is docked on the left, shown on load and toggled
 * from the shell for the rest of the tab's life, collapsing to a strip (`SidebarStrip`); below,
 * there is none: the phone shell's inbox lists the conversations. Hosts the worktree dialogs and
 * sheet (`WorktreeActionsProvider`), the Delete dialog (`DeleteConversationProvider`) and, inside
 * them, the keyboard shortcuts (`KeyboardProvider`, `ShellCommands`, and on desktop
 * `sidebar.toggle`); the shortcuts' help button sits beside the toggle in the docked sidebar's
 * titlebar row. While the docked sidebar is collapsed, <html> carries `data-sidebar="collapsed"`,
 * which moves the window's chrome colour (`index.css`).
 */
export function AppShell({ children }: { children: ReactNode }) {
  useServiceWorkerMessages();
  useBadgeSync();
  useLaunchQueue();
  const desktop = useIsDesktop();
  const [sidebarOpen, setSidebarOpen] = useState(true);
  const sidebarCollapsed = desktop && !sidebarOpen;
  useEffect(() => {
    if (!sidebarCollapsed) return;
    document.documentElement.dataset.sidebar = "collapsed";
    return () => {
      delete document.documentElement.dataset.sidebar;
    };
  }, [sidebarCollapsed]);
  // The toggle lives in the sidebar while open and in the strip while hidden, so it remounts on
  // every toggle; the new one takes over focus.
  const focusToggle = useRef(false);
  const toggleRef = useCallback((button: HTMLButtonElement | null) => {
    if (button && focusToggle.current) {
      focusToggle.current = false;
      button.focus();
    }
  }, []);
  const toggle = (
    <Button
      ref={toggleRef}
      variant="ghost"
      size="icon"
      aria-label="Toggle sidebar"
      aria-expanded={sidebarOpen}
      aria-controls={SIDEBAR_ID}
      onClick={() => {
        focusToggle.current = true;
        setSidebarOpen((open) => !open);
      }}
    >
      {sidebarOpen ? <PanelLeftCloseIcon /> : <PanelLeftOpenIcon />}
    </Button>
  );
  return (
    <WorktreeActionsProvider>
      <DeleteConversationProvider>
        <KeyboardProvider>
          <ShellCommands />
          {desktop && (
            <SidebarCommand
              onToggle={() => {
                // Focus stays put unless it's in the sidebar, whose contents swap on every toggle.
                if (document.getElementById(SIDEBAR_ID)?.contains(document.activeElement)) {
                  focusToggle.current = true;
                }
                setSidebarOpen((open) => !open);
              }}
            />
          )}
          <div className="flex min-h-dvh overflow-x-clip bg-page text-foreground">
            {desktop && (
              <aside
                id={SIDEBAR_ID}
                data-region="side"
                className={cn(
                  "sticky top-0 flex h-dvh shrink-0 flex-col border-r bg-sidebar",
                  sidebarOpen
                    ? "w-(--sidebar-width) pt-[env(safe-area-inset-top)] [--titlebar-right:calc(100vw-var(--sidebar-width))]"
                    : "w-10 items-center pt-[max(0.25rem,env(safe-area-inset-top),env(titlebar-area-height,0px))]",
                )}
              >
                {sidebarOpen ? (
                  <Sidebar
                    action={
                      <>
                        {toggle}
                        <ShortcutsButton className="ml-auto" />
                      </>
                    }
                  />
                ) : (
                  <SidebarStrip toggle={toggle} />
                )}
              </aside>
            )}
            <div
              className={cn(
                "min-w-0 flex-1",
                desktop &&
                  (sidebarOpen
                    ? "[--titlebar-left:var(--sidebar-width)]"
                    : "[--titlebar-left:2.5rem]"),
              )}
            >
              <OfflineBanner />
              {children}
            </div>
          </div>
        </KeyboardProvider>
      </DeleteConversationProvider>
    </WorktreeActionsProvider>
  );
}
