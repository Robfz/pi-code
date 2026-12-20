import { cn } from "@/lib/utils";

/**
 * A context meter's fill for a usage percentage: neutral, red from 80%. Amber is kept for "needs
 * input".
 */
export function contextTone(percent: number | null | undefined): string {
  return percent !== null && percent !== undefined && percent >= 80
    ? "bg-status-error"
    : "bg-muted-foreground";
}

/** Marks a branch with uncommitted changes: a muted dot, as amber is kept for "needs input". */
export function UncommittedDot() {
  return (
    <span
      data-testid="status-dirty"
      role="img"
      aria-label="uncommitted changes"
      title="Uncommitted changes"
      className="size-1.5 shrink-0 rounded-full bg-muted-foreground"
    />
  );
}

/** The context meter (mockup `.mini-bar`): a 40px bar filled to `percent` in `contextTone`. */
export function ContextMeter({ percent }: { percent: number }) {
  return (
    <span
      data-testid="context-bar"
      className="h-1 w-10 shrink-0 overflow-hidden rounded-full bg-input"
    >
      <span
        className={cn("block h-full rounded-full", contextTone(percent))}
        style={{ width: `${Math.min(100, Math.max(0, percent))}%` }}
      />
    </span>
  );
}
