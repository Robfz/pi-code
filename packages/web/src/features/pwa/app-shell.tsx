import { useParams } from "@tanstack/react-router";
import { PanelLeftCloseIcon, PanelLeftOpenIcon } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useReducer, useRef } from "react";
import { RoundButton } from "@/components/round-button";
import {
  INITIAL_SIDEBAR,
  ROOMY_QUERY,
  SIDEBAR_WIDTH,
  STRIP_WIDTH,
  shellStyle,
  sidebarReducer,
} from "@/features/desktop/desktop-layout";
import {
  KeyboardProvider,
  ShortcutsButton,
  useCommand,
} from "@/features/keyboard/keyboard-provider";
import { ShellCommands } from "@/features/keyboard/shell-commands";
import { usePaneOpen } from "@/features/review/review-state";
import { DeleteConversationProvider } from "@/features/sessions/delete-conversation";
import { Sidebar } from "@/features/sidebar/sidebar";
import { SidebarStrip } from "@/features/sidebar/sidebar-strip";
import { WorktreeActionsProvider } from "@/features/worktrees/worktree-actions";
import { useIsDesktop, useMediaQuery } from "@/lib/use-media-query";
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
 * every screen. Hosts the worktree dialogs and sheet (`WorktreeActionsProvider`), the Delete
 * dialog (`DeleteConversationProvider`) and, inside them, the keyboard shortcuts
 * (`KeyboardProvider`, `ShellCommands`, and on desktop `sidebar.toggle`).
 *
 * Desktop (≥1024px, mockup screen E): the sidebar sits on the backdrop at the left, toggled for the
 * rest of the tab's life between its 280px docked width and a strip (`SidebarStrip`); the screens
 * render their panels (`DesktopPanel`) in the content column, inset 8px from the window. While
 * the open review pane would leave the main panel under 560px the sidebar collapses to the strip,
 * and reopens when the pane closes unless the user toggled it meanwhile (`sidebarReducer`). The
 * shell sets `--side-width`, `--panel-gap` and `--pane-width` from `desktop-layout.ts`
 * (`shellStyle`). Phones
 * have no sidebar: the phone shell's inbox lists the conversations.
 */
export function AppShell({ children }: { children: ReactNode }) {
  useServiceWorkerMessages();
  useBadgeSync();
  useLaunchQueue();
  const desktop = useIsDesktop();
  const roomy = useMediaQuery(ROOMY_QUERY);
  const agentId = useParams({ strict: false }).agentId;
  const paneOpen = usePaneOpen(agentId);
  const crowded = desktop && paneOpen && !roomy;
  const [sidebar, dispatch] = useReducer(sidebarReducer, INITIAL_SIDEBAR);
  useEffect(() => dispatch({ type: "crowded", crowded }), [crowded]);
  const sidebarOpen = sidebar.open;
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
    <RoundButton
      ref={toggleRef}
      quiet
      aria-label="Toggle sidebar"
      title="Toggle sidebar"
      aria-expanded={sidebarOpen}
      aria-controls={SIDEBAR_ID}
      onClick={() => {
        focusToggle.current = true;
        dispatch({ type: "toggle" });
      }}
    >
      {sidebarOpen ? <PanelLeftCloseIcon /> : <PanelLeftOpenIcon />}
    </RoundButton>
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
                dispatch({ type: "toggle" });
              }}
            />
          )}
          {desktop ? (
            <div
              data-testid="desktop-shell"
              style={shellStyle(sidebarOpen ? SIDEBAR_WIDTH : STRIP_WIDTH)}
              className="flex h-dvh overflow-clip bg-canvas-page text-foreground"
            >
              {/* The gap above the panels drags the window under Window Controls Overlay. */}
              <div aria-hidden className="titlebar fixed inset-x-0 top-0 h-(--panel-gap)" />
              <aside
                id={SIDEBAR_ID}
                className="flex h-dvh w-(--side-width) shrink-0 flex-col pt-[env(safe-area-inset-top)] pb-[env(safe-area-inset-bottom)] [--titlebar-right:calc(100vw-var(--side-width))]"
              >
                {sidebarOpen ? (
                  <Sidebar
                    actions={
                      <>
                        <ShortcutsButton />
                        {toggle}
                      </>
                    }
                  />
                ) : (
                  <SidebarStrip toggle={toggle} />
                )}
              </aside>
              <div className="flex min-w-0 flex-1 flex-col pt-[max(var(--panel-gap),env(safe-area-inset-top))] pr-(--panel-gap) pb-[max(var(--panel-gap),env(safe-area-inset-bottom))] [--titlebar-left:var(--side-width)]">
                <OfflineBanner />
                {children}
              </div>
            </div>
          ) : (
            <div className="flex min-h-dvh overflow-x-clip bg-page text-foreground">
              <div className="min-w-0 flex-1">
                <OfflineBanner />
                {children}
              </div>
            </div>
          )}
        </KeyboardProvider>
      </DeleteConversationProvider>
    </WorktreeActionsProvider>
  );
}
