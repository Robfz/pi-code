import type { ComponentProps, ReactNode } from "react";
import { cn } from "@/lib/utils";

/**
 * A desktop panel (mockup `.ds-panel`): a surface with 16px corners on the shell's backdrop,
 * filling the content column the shell insets from the window's edges. The screens' desktop
 * branches render their content in one (the conversation: two, with the review pane).
 */
export function DesktopPanel({ className, ...props }: ComponentProps<"section">) {
  return (
    <section
      data-testid="desktop-panel"
      className={cn(
        "relative flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden rounded-16 bg-background",
        className,
      )}
      {...props}
    />
  );
}

/**
 * A panel's 60px header row (mockup `.ds-head`), the last button 12px from the panel's edge.
 * Under Window Controls Overlay it drags the window and pads clear of the window controls
 * (`titlebar`), its own padding in `--titlebar-pad-left` / `--titlebar-pad-right`, which
 * `className` may override.
 */
export function PanelHeader({
  className,
  inert,
  children,
}: {
  className?: string;
  inert?: boolean | undefined;
  children: ReactNode;
}) {
  return (
    <header
      inert={inert}
      className={cn(
        "titlebar flex h-15 min-w-0 shrink-0 items-center gap-3 pr-(--titlebar-pad-right) pl-(--titlebar-pad-left) [--titlebar-pad-left:1rem] [--titlebar-pad-right:0.75rem]",
        className,
      )}
    >
      {children}
    </header>
  );
}

/** A panel header's title: 16px semibold, the first to truncate. */
export function PanelTitle({ children }: { children: ReactNode }) {
  return <h1 className="min-w-0 shrink truncate text-base leading-5 font-semibold">{children}</h1>;
}
