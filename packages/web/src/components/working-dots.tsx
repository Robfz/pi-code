import { cn } from "@/lib/utils";

/**
 * Three accent dots that bob in turn: a line's live indicator, in its 16px icon column. Static
 * under reduced motion.
 */
export function WorkingDots({ className }: { className?: string }) {
  return (
    <span
      aria-hidden
      data-slot="working-dots"
      className={cn("inline-flex shrink-0 items-center gap-0.5", className)}
    >
      {["0s", "0.15s", "0.3s"].map((delay) => (
        <i
          key={delay}
          style={{ animationDelay: delay }}
          className="size-1 rounded-full bg-brand animate-dot"
        />
      ))}
    </span>
  );
}
