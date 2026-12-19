import type { ReactNode } from "react";
import { PhoneBackButton, PhoneHeader, PhoneTitle } from "@/features/phone/phone-header";
import { useIsDesktop } from "@/lib/use-media-query";
import { cn } from "@/lib/utils";

/**
 * A screen's top bar, like the conversation header: full width, 40px row on its region's chrome
 * (the review pane's inside it); the title bar under Window Controls Overlay (`titlebar`).
 */
export function ScreenHeader({ children }: { children: ReactNode }) {
  return (
    <header className="titlebar box-content flex h-10 min-w-0 shrink-0 items-center gap-1 bg-chrome-main px-3 in-data-[region=side]:bg-chrome-side pt-[env(safe-area-inset-top)]">
      {children}
    </header>
  );
}

/**
 * Simple screen shell: a header with the title, then content (defaults to "Coming soon.").
 * Desktop's header holds `back` when given (the sidebar is the way back otherwise); the phone's is
 * the phone header with its back button. `centered` centers the content in the space below the
 * header, for a lone empty state.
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
  const desktop = useIsDesktop();
  return (
    <div className={cn("flex min-h-dvh w-full flex-col", !desktop && "bg-canvas-page")}>
      {desktop ? (
        <ScreenHeader>
          {back}
          <h1 className="truncate text-sm font-medium">{title}</h1>
        </ScreenHeader>
      ) : (
        <PhoneHeader>
          <PhoneBackButton fallback={{ to: "/" }} />
          <PhoneTitle title={title} />
        </PhoneHeader>
      )}
      <div
        className={cn(
          "mx-auto w-full max-w-2xl px-4 text-sm text-muted-foreground",
          centered ? "flex flex-1 flex-col items-center justify-center pb-12" : "pt-4",
        )}
      >
        {children ?? "Coming soon."}
      </div>
    </div>
  );
}
