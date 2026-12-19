import { LightbulbIcon } from "lucide-react";
import { CollapsibleRow } from "@/components/collapsible-row";
import { WorkingDots } from "@/components/working-dots";
import { formatSeconds } from "@/lib/time";
import { useConversation } from "@/store/context";
import { useRowOpen } from "@/store/ui-prefs";

/** The last non-blank line, trimmed; scans back from the end instead of splitting the text. */
function lastLine(text: string): string {
  let end = text.length;
  while (end > 0) {
    const start = text.lastIndexOf("\n", end - 1) + 1;
    const line = text.slice(start, end).trim();
    if (line !== "") return line;
    end = start - 1;
  }
  return "";
}

/**
 * A thinking block's row: "Thinking" with its latest line while it streams, then "Thought for
 * 12s" (from the streaming block's `startedAt` / `endedAt`, else the live state's `thinkingMs`
 * under `durationKey`), or "Thought" when the duration is unknown. Open by default in Detailed.
 */
export function Thinking({
  text,
  live = false,
  redacted = false,
  startedAt,
  endedAt,
  durationKey,
}: {
  text: string;
  live?: boolean;
  redacted?: boolean;
  startedAt?: number;
  endedAt?: number;
  /** A committed block's `thinkingMs` key (`thinkingKey`). */
  durationKey?: string;
}) {
  const recorded = useConversation((s) =>
    durationKey === undefined ? undefined : s.live.thinkingMs[durationKey],
  );
  const [open, setOpen] = useRowOpen((density) => density === "detailed");
  const durationMs =
    startedAt !== undefined && endedAt !== undefined ? endedAt - startedAt : recorded;

  if (redacted) {
    return (
      <CollapsibleRow
        data-testid="thinking"
        icon={<LightbulbIcon />}
        label={<span className="font-medium text-subtle-foreground">Thought (redacted)</span>}
      />
    );
  }
  if (!live && text.trim() === "") return null;

  const preview = live ? lastLine(text) : "";
  return (
    <CollapsibleRow
      data-testid="thinking"
      open={open}
      onOpenChange={setOpen}
      icon={live ? <WorkingDots /> : <LightbulbIcon />}
      label={
        live ? (
          <span className="shimmer font-medium">Thinking</span>
        ) : (
          <>
            <span className="font-medium text-subtle-foreground">Thought</span>
            {durationMs !== undefined && (
              <span className="tabular-nums">for {formatSeconds(durationMs)}</span>
            )}
          </>
        )
      }
      collapsed={
        preview ? (
          <div
            data-testid="thinking-preview"
            className="-mt-2 mb-1 truncate pr-(--inset) pl-(--label-col) text-sm text-faint-foreground"
          >
            {preview}
          </div>
        ) : undefined
      }
    >
      <div className="pr-10 pb-2 pl-(--label-col) text-sm whitespace-pre-wrap break-words text-muted-foreground">
        {text.trim()}
      </div>
    </CollapsibleRow>
  );
}
