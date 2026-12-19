import { cn } from "@/lib/utils";

/**
 * Stop's glyph: a 12px rounded square in the current colour, centred in a box `className` sizes
 * (an icon's slot in a menu row, or none in a button).
 */
export function StopGlyph({ className }: { className?: string | undefined }) {
  return (
    <span aria-hidden className={cn("flex shrink-0 items-center justify-center", className)}>
      <span className="size-3 rounded-xs bg-current" />
    </span>
  );
}
