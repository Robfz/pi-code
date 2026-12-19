import type { ReactNode } from "react";
import { DesktopPanel, PanelHeader, PanelTitle } from "@/features/desktop/desktop-panel";
import { PhoneBackButton, PhoneHeader, PhoneTitle } from "@/features/phone/phone-header";
import { useIsDesktop } from "@/lib/use-media-query";
import { cn } from "@/lib/utils";

/**
 * A screen's shell, a header with the title and then content scrolling under it: on desktop a
 * panel (`DesktopPanel`) with its 60px header, holding `back` when given (the sidebar is the way
 * back otherwise) and `actions` at its right end; on phones the phone header with its back
 * button.
 */
export function ScreenShell({
  title,
  back,
  actions,
  children,
}: {
  title: string;
  /** Desktop's back control. */
  back?: ReactNode;
  /** Desktop's header actions, at its right end. */
  actions?: ReactNode;
  children: ReactNode;
}) {
  const desktop = useIsDesktop();
  if (desktop) {
    return (
      <DesktopPanel>
        <PanelHeader className={cn(back !== undefined && "gap-2 [--titlebar-pad-left:0.75rem]")}>
          {back}
          <PanelTitle>{title}</PanelTitle>
          {actions && (
            <>
              <span className="flex-1" />
              {actions}
            </>
          )}
        </PanelHeader>
        <div className="flex min-h-0 flex-1 flex-col overflow-y-auto">{children}</div>
      </DesktopPanel>
    );
  }
  return (
    <div className="flex min-h-dvh w-full flex-col bg-canvas-page">
      <PhoneHeader>
        <PhoneBackButton fallback={{ to: "/" }} />
        <PhoneTitle title={title} />
      </PhoneHeader>
      {children}
    </div>
  );
}

/**
 * Simple screen (`ScreenShell`) with a title, then content (defaults to "Coming soon.").
 * `centered` centers the content in the space below the header, for a lone empty state.
 */
export function PlaceholderScreen({
  title,
  back,
  centered = false,
  children,
}: {
  title: string;
  /** Desktop's back control. */
  back?: ReactNode;
  centered?: boolean;
  children?: ReactNode;
}) {
  return (
    <ScreenShell title={title} back={back}>
      <div
        className={cn(
          "mx-auto w-full max-w-2xl px-4 text-sm text-muted-foreground",
          centered ? "flex flex-1 flex-col items-center justify-center pb-12" : "pt-4",
        )}
      >
        {children ?? "Coming soon."}
      </div>
    </ScreenShell>
  );
}
