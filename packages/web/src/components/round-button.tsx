import { Slot } from "radix-ui";
import type { ComponentProps } from "react";
import { cn } from "@/lib/utils";

/**
 * Round buttons (mockup `.icon-btn`), in both shells' chrome: `--btn` across on a `--chip` tint with a
 * 20px icon; `quiet` drops the tint for a muted icon.
 */
export function RoundButton({
  className,
  asChild = false,
  quiet = false,
  ...props
}: ComponentProps<"button"> & { asChild?: boolean; quiet?: boolean }) {
  const Comp = asChild ? Slot.Root : "button";
  return (
    <Comp
      data-slot="round-button"
      className={cn(
        "inline-flex size-(--btn) shrink-0 items-center justify-center rounded-full outline-none transition-[background-color,transform] duration-(--t-fast) ease-standard focus-visible:ring-2 focus-visible:ring-ring/50 active:scale-[0.97] disabled:pointer-events-none disabled:opacity-50 [&_svg]:pointer-events-none [&_svg]:size-(--ic-btn) [&_svg]:shrink-0",
        quiet
          ? "text-muted-foreground hover:bg-chip hover:text-foreground"
          : "bg-chip text-foreground hover:bg-[color-mix(in_oklab,var(--chip),var(--foreground)_6%)]",
        className,
      )}
      {...(asChild ? {} : { type: "button" as const })}
      {...props}
    />
  );
}
