import { cn } from "@/lib/utils";

type Percent = number | null | undefined;

/** Whether context usage is high enough to flag: from 80%. */
const contextHigh = (percent: Percent) =>
  percent !== null && percent !== undefined && percent >= 80;

/**
 * A context meter's fill for a usage percentage: neutral, red from 80%. Amber is kept for "needs
 * input".
 */
export function contextTone(percent: Percent): string {
  return contextHigh(percent) ? "bg-status-error" : "bg-muted-foreground";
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

/**
 * The context ring: an icon-sized circle whose arc, from 12 o'clock, fills to `percent` in the
 * `contextTone` colors. An unknown percent shows the track alone.
 */
export function ContextRing({ percent }: { percent: Percent }) {
  const known = percent !== null && percent !== undefined;
  return (
    <svg data-testid="context-ring" viewBox="0 0 16 16" fill="none" strokeWidth={2} aria-hidden>
      <circle cx="8" cy="8" r="6" className="stroke-input" />
      {known && (
        <circle
          data-testid="context-ring-arc"
          cx="8"
          cy="8"
          r="6"
          pathLength={100}
          strokeDasharray={100}
          strokeDashoffset={100 - Math.min(100, Math.max(0, percent))}
          transform="rotate(-90 8 8)"
          className={contextHigh(percent) ? "stroke-status-error" : "stroke-muted-foreground"}
        />
      )}
    </svg>
  );
}
