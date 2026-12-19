import { SheetClose } from "@/components/ui/sheet";

/**
 * A phone bottom sheet's surface (mockup `.sheet`): 24px top corners, no border, the popover
 * fill with a top highlight, padded clear of the bottom safe area. Its children pad themselves.
 */
export const phoneSheetClass =
  "max-h-[88dvh] gap-0 rounded-t-24 border-t-0 bg-popover pb-[calc(env(safe-area-inset-bottom)+1rem)] shadow-[inset_0_1px_0_var(--input),0_-10px_40px_-12px_oklch(0_0_0/0.4)] duration-300 ease-standard";

/** The scrim behind a phone sheet: a plain dim, no blur. */
export const phoneScrimClass =
  "bg-black/30 supports-backdrop-filter:backdrop-blur-none dark:bg-black/60";

/** The grabber at a phone sheet's top, which closes it when tapped. */
export function SheetGrabber() {
  return (
    <SheetClose
      aria-label="Close"
      className="relative block h-6 w-full shrink-0 outline-none before:absolute before:top-2 before:left-1/2 before:h-1 before:w-9 before:-translate-x-1/2 before:rounded-full before:bg-faint-foreground/55 focus-visible:before:bg-ring"
    />
  );
}
