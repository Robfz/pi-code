import { ChevronRightIcon } from "lucide-react";
import { type ComponentProps, type ReactNode, useState } from "react";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { cn } from "@/lib/utils";

export interface CollapsibleRowProps extends Omit<ComponentProps<"div">, "children" | "title"> {
  /** The lead column's icon. */
  icon?: ReactNode;
  label: ReactNode;
  /** Before the chevron, right-aligned (a duration). */
  tail?: ReactNode;
  /** The body. Without one the row has no chevron and doesn't toggle. */
  children?: ReactNode;
  open?: boolean;
  defaultOpen?: boolean;
  onOpenChange?: (open: boolean) => void;
  /** Under the row while it's collapsed (a live preview, a Review button). */
  collapsed?: ReactNode;
  /**
   * Inside a card or bubble: a 32px row (28px from `lg`) without the step line's inset, at UI
   * size. Its hit area still reaches 44px on phones.
   */
  nested?: boolean;
  labelClassName?: string;
  bodyClassName?: string;
}

/** A control's hit area reaches 44px on phones without changing its look, from 32px tall. */
export const PHONE_HIT_AREA =
  "relative max-lg:after:absolute max-lg:after:inset-x-0 max-lg:after:-inset-y-1.5";

/** Press and hover fills of a tappable row, and its focus ring. */
export const ROW_INTERACTION =
  "outline-none transition-colors duration-(--t-fast) focus-visible:ring-2 focus-visible:ring-ring/50 active:bg-accent [@media(hover:hover)]:hover:bg-accent";

/**
 * The transcript's one disclosure (`docs/design/09-ui-overhaul.md`, "Collapsible"): a step line
 * (icon, label, then tail and chevron on the right) over a body that opens with a height
 * animation. A step line is `--row-1` tall (44px on phones, 36px from `lg`) and inset by
 * `--inset`, so its icon and label sit on the same columns as the cards' contents.
 */
export function CollapsibleRow({
  icon,
  label,
  tail,
  children,
  open: openProp,
  defaultOpen = false,
  onOpenChange,
  collapsed,
  nested = false,
  labelClassName,
  bodyClassName,
  className,
  ...rest
}: CollapsibleRowProps) {
  const [innerOpen, setInnerOpen] = useState(defaultOpen);
  const hasBody = children !== undefined && children !== null && children !== false;
  const open = hasBody && (openProp ?? innerOpen);
  const setOpen = (next: boolean) => {
    if (openProp === undefined) setInnerOpen(next);
    onOpenChange?.(next);
  };

  const row = cn(
    "group/row relative flex w-full min-w-0 items-center gap-3 text-left select-none",
    nested
      ? "min-h-8 rounded-8 text-sm lg:min-h-7"
      : "min-h-(--row-1) rounded-12 px-(--inset) text-step text-muted-foreground",
  );

  const content = (
    <>
      {icon && (
        <span
          data-slot="row-icon"
          className="flex size-(--ic-row) shrink-0 items-center justify-center text-faint-foreground [&_svg]:size-(--ic-row)"
        >
          {icon}
        </span>
      )}
      <span
        className={cn(
          "flex min-w-0 flex-1 items-baseline gap-1.5 overflow-hidden whitespace-nowrap",
          labelClassName,
        )}
      >
        {label}
      </span>
      {(tail || hasBody) && (
        <span
          data-slot="row-tail"
          className="flex shrink-0 items-center gap-2 text-meta text-faint-foreground tabular-nums"
        >
          {tail}
          {hasBody && (
            <ChevronRightIcon
              aria-hidden
              className="size-(--ic-row) transition-transform duration-(--t-enter) ease-standard group-data-[state=open]/row:rotate-90"
            />
          )}
        </span>
      )}
    </>
  );

  if (!hasBody) {
    return (
      <div className={cn("min-w-0", className)} {...rest}>
        <div className={row}>{content}</div>
        {collapsed}
      </div>
    );
  }

  return (
    <Collapsible open={open} onOpenChange={setOpen} className={cn("min-w-0", className)} {...rest}>
      <CollapsibleTrigger
        className={cn(row, "cursor-pointer", ROW_INTERACTION, nested && PHONE_HIT_AREA)}
      >
        {content}
      </CollapsibleTrigger>
      {!open && collapsed}
      {/* Positioned, so it paints over the trigger's phone hit area where they overlap. */}
      <CollapsibleContent className="relative overflow-hidden duration-(--t-enter) ease-standard data-[state=closed]:animate-collapsible-up data-[state=open]:animate-collapsible-down">
        <div className={bodyClassName}>{children}</div>
      </CollapsibleContent>
    </Collapsible>
  );
}
