import { Link, type LinkProps, useLocation, useRouter } from "@tanstack/react-router";
import { ChevronLeftIcon } from "lucide-react";
import type { ReactNode } from "react";
import { RoundButton } from "@/components/round-button";
import { cn } from "@/lib/utils";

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
 * Going back as the phone header's back button does: `goBack` returns `depth` in-app entries
 * (`history.go(-depth)`, so going back doesn't grow the history) while that many lie below this
 * one (`canGoBack`), or else replaces this entry with `fallback`.
 */
export function useGoBack(
  fallback: BackFallback,
  depth = 1,
): { canGoBack: boolean; goBack(): void } {
  const router = useRouter();
  const index = useLocation({ select: (location) => location.state.__TSR_index });
  const canGoBack = index >= depth;
  return {
    canGoBack,
    goBack: () => {
      if (canGoBack) router.history.go(-depth);
      else void router.navigate({ ...(fallback as LinkProps), replace: true });
    },
  };
}

/**
 * The phone header's back button (`useGoBack`). Without the entries to go back to it's a link to
 * `fallback` that replaces this entry: pushing would leave this page under the fallback, where
 * the fallback's own back button would return to it.
 */
export function PhoneBackButton({
  fallback,
  label = "Back",
  depth,
}: {
  fallback: BackFallback;
  label?: string;
  /** The entries back goes, 1 by default. */
  depth?: number;
}) {
  const { canGoBack, goBack } = useGoBack(fallback, depth);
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
