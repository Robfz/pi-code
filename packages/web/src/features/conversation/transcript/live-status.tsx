import { CircleAlertIcon } from "lucide-react";
import { useShallow } from "zustand/react/shallow";
import { WorkingDots } from "@/components/working-dots";
import { formatSeconds } from "@/lib/time";
import { useElapsed } from "@/lib/use-elapsed";
import { useConversation } from "@/store/context";
import { selectActiveBranch, selectRun } from "@/store/selectors";
import { type LiveActivity, selectLiveActivity } from "@/store/tool-status";
import { useUiPrefs } from "@/store/ui-prefs";
import "@/tools";
import { runningPhrase } from "@/tools/registry";

/** "Compacting context", "Retrying 2/3 · reason", "Thinking", "Reading foo.ts" or "Working". */
function phrase(activity: LiveActivity): string {
  switch (activity.kind) {
    case "compacting":
      return "Compacting context";
    case "retrying": {
      const { attempt, maxAttempts, errorMessage } = activity.retry;
      return `Retrying ${attempt}/${maxAttempts} · ${errorMessage}`;
    }
    case "thinking":
      return "Thinking";
    case "tool":
      return runningPhrase(activity.call);
    case "working":
      return "Working";
  }
}

function RunTimer({ startedAt }: { startedAt: number }) {
  const elapsed = useElapsed(startedAt) ?? 0;
  return (
    // The chevron's slot stays empty, so the time ends where the rows' durations do.
    <span
      data-testid="live-timer"
      className="ml-auto shrink-0 pr-[calc(var(--ic-row)+0.5rem)] text-meta text-faint-foreground tabular-nums"
    >
      {formatSeconds(elapsed)}
    </span>
  );
}

/** A run that failed outside an assistant message (an assistant error shows on its message). */
function RunError() {
  const run = useConversation(selectRun);
  const lastAssistantError = useConversation((s) => {
    const branch = selectActiveBranch(s);
    for (let i = branch.length - 1; i >= 0; i--) {
      const entry = branch[i];
      if (entry?.type === "message" && entry.message.role === "assistant") {
        return entry.message.errorMessage;
      }
    }
    return undefined;
  });
  if (run.active || !run.lastError || run.lastError === lastAssistantError) return null;
  return (
    <div
      role="alert"
      className="flex items-start gap-3 rounded-12 bg-status-error-soft px-(--inset) py-3 text-sm text-status-error-text"
    >
      <CircleAlertIcon className="mt-0.5 size-(--ic-row) shrink-0" />
      <span className="break-words">{run.lastError}</span>
    </div>
  );
}

/**
 * The live turn's last line (`docs/design/09-ui-overhaul.md`, "Live-status row"): the working
 * dots, what the agent is doing and, on the right, for how long: "Running pnpm test … 42s".
 * Outside Compact it only shows when no row above shimmers, so it never repeats a running row.
 * Then the run's error, if any.
 */
export function LiveStatusRow() {
  const activity = useConversation(
    useShallow((s) => {
      const activity = selectLiveActivity(s);
      return activity && { phrase: phrase(activity), rowShimmers: activity.rowShimmers };
    }),
  );
  const startedAt = useConversation((s) => s.live.run.startedAt);
  const compact = useUiPrefs((s) => s.density === "compact");
  const shown = activity !== undefined && (compact || !activity.rowShimmers);
  return (
    <>
      {shown && (
        <div
          data-testid="live-status"
          className="flex min-h-(--row-1) min-w-0 items-center gap-3 px-(--inset) text-step whitespace-nowrap"
        >
          <span className="flex w-(--ic-row) shrink-0 justify-center">
            <WorkingDots />
          </span>
          <span className="shimmer min-w-0 truncate">{activity.phrase}</span>
          {startedAt !== undefined && <RunTimer startedAt={startedAt} />}
        </div>
      )}
      <RunError />
    </>
  );
}
