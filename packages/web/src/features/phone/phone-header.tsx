import { Link, type LinkProps, useCanGoBack, useRouter } from "@tanstack/react-router";
import { ChevronLeftIcon } from "lucide-react";
import { Slot } from "radix-ui";
import type { ComponentProps, ReactNode } from "react";
import { cn } from "@/lib/utils";

/**
 * The phone shell's round buttons (mockup `.icon-btn`): `--btn` across on a `--chip` tint with a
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

/**
 * The phone shell's header (mockup `.ph-header`): `--header-h` tall under the top safe area, its
 * round buttons 16px from the edges. `className` adds to it (the inbox's compact title).
 */
export function PhoneHeader({
  children,
  className,
  inert,
}: {
  children: ReactNode;
  className?: string;
  inert?: boolean | undefined;
}) {
  return (
    <header
      inert={inert}
      data-testid="phone-header"
      className={cn(
        "relative z-10 box-content flex h-(--header-h) shrink-0 items-center gap-2 px-4 pt-[env(safe-area-inset-top)]",
        className,
      )}
    >
      {children}
    </header>
  );
}

/**
 * A phone header's title block (mockup `.ph-title`), 4px past the back button: the page's heading
 * in 17px semibold, truncated, over an optional 13px muted subtitle.
 */
export function PhoneTitle({
  title,
  subtitle,
  children,
}: {
  title: ReactNode;
  subtitle?: ReactNode;
  /** Laid over the block, e.g. a button opening the page's menu. */
  children?: ReactNode;
}) {
  return (
    <div className="relative flex min-w-0 flex-1 flex-col justify-center self-stretch pl-1">
      <h1 className="truncate text-[17px] leading-5 font-semibold">{title}</h1>
      {subtitle !== undefined && (
        <div className="flex min-w-0 items-center gap-2 overflow-hidden text-meta whitespace-nowrap text-muted-foreground">
          {subtitle}
        </div>
      )}
      {children}
    </div>
  );
}

type BackFallback = Pick<LinkProps, "to" | "params" | "search">;

/**
 * Going back as the phone header's back button does: `goBack` returns to the previous in-app
 * entry (`history.back()`, so going back doesn't grow the history) while `canGoBack`, or, when the
 * app opened on this page, replaces this entry with `fallback`.
 */
export function useGoBack(fallback: BackFallback): { canGoBack: boolean; goBack(): void } {
  const router = useRouter();
  const canGoBack = useCanGoBack();
  return {
    canGoBack,
    goBack: () => {
      if (canGoBack) router.history.back();
      else void router.navigate({ ...(fallback as LinkProps), replace: true });
    },
  };
}

/**
 * The phone header's back button (`useGoBack`). Without a previous entry it's a link to
 * `fallback` that replaces this entry: pushing would leave this page under the fallback, where
 * the fallback's own back button would return to it.
 */
export function PhoneBackButton({
  fallback,
  label = "Back",
}: {
  fallback: BackFallback;
  label?: string;
}) {
  const { canGoBack, goBack } = useGoBack(fallback);
  if (canGoBack) {
    return (
      <RoundButton aria-label={label} onClick={goBack}>
        <ChevronLeftIcon />
      </RoundButton>
    );
  }
  return (
    <RoundButton asChild>
      <Link {...(fallback as LinkProps)} replace aria-label={label}>
        <ChevronLeftIcon />
      </Link>
    </RoundButton>
  );
}
