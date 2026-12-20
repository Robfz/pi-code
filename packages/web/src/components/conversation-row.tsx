import type { ReactNode } from "react";
import { StatusDot } from "@/components/agent-status";
import type { AgentStatusKind } from "@/lib/agent-status";

/**
 * A two-line conversation row's own element (`Link` or `button`): `--row-pad-y` / `--row-pad-x`
 * padding, at least 64px tall on phones (56px in the desktop sidebar, which sets smaller padding
 * and `--fs-row-title` / `--fs-row-meta`), tinted while pressed. In a list, `rowDividerClass` on
 * its item draws the hairline from the title column.
 */
export const conversationRowClass =
  "relative flex w-full min-w-0 items-start gap-3 px-(--row-pad-x) py-(--row-pad-y) text-left outline-none transition-colors duration-(--t-fast) active:bg-chip focus-visible:bg-chip disabled:opacity-60";

/** An inset hairline above every row but the first, from the title column to the end padding. */
export const rowDividerClass =
  "relative not-first:before:absolute not-first:before:top-0 not-first:before:right-(--row-pad-x) not-first:before:left-[calc(var(--row-pad-x)+28px)] not-first:before:h-px not-first:before:bg-border";

/**
 * A conversation row's content (mockup `.session-row`): the status in a 16px lead column level
 * with the title, the title on the first line, and the meta line under it, its text truncating
 * before the time at its end.
 */
export function ConversationRowContent({
  status,
  title,
  meta,
  at,
  time,
}: {
  status: AgentStatusKind;
  title: string;
  meta?: ReactNode;
  /** The row's recency (epoch ms). */
  at: number;
  /** `at` as shown ("2m ago"). */
  time: string;
}) {
  return (
    <>
      <span className="flex h-5 w-4 shrink-0 items-center justify-center">
        <StatusDot status={status} />
      </span>
      <span className="flex min-w-0 flex-1 flex-col gap-1">
        <span
          data-testid="conversation-row-title"
          className="truncate text-[length:var(--fs-row-title)] leading-5 font-medium"
        >
          {title}
        </span>
        <span className="flex min-w-0 items-center text-[length:var(--fs-row-meta)] leading-4 text-muted-foreground">
          <span className="min-w-0 truncate">{meta}</span>
          <time
            dateTime={new Date(at).toISOString()}
            className="ml-auto shrink-0 pl-2 text-faint-foreground tabular-nums"
          >
            {time}
          </time>
        </span>
      </span>
    </>
  );
}
