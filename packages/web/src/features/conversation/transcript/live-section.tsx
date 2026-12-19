import { useConversation } from "@/store/context";
import { selectBash } from "@/store/selectors";
import { BashExecutionView, bashFromResult } from "./bash-execution";
import { LiveStatusRow } from "./live-status";

/** `!` / `!!` commands in flight (committed as `bashExecution` entries when done). */
function BashRuns() {
  const bash = useConversation(selectBash);
  return Object.entries(bash).map(([id, run]) => (
    <BashExecutionView
      key={id}
      bash={{
        ...bashFromResult(run.command, run.output, run.done),
        excludeFromContext: run.excludeFromContext === true,
      }}
      running={run.done === undefined}
    />
  ));
}

/**
 * After the turns: `!cmd` runs in flight and the live-status row. Pulled up to sit as close to
 * the last turn, whose line it is, as a step line to the block before it: the `1rem` it takes
 * back is the transcript column's `gap-4` (`conversation-screen.tsx`).
 */
export function LiveSection() {
  return (
    <div
      data-testid="live"
      className="-mt-[calc(1rem-var(--tx-step-gap))] flex flex-col gap-(--tx-step-gap) empty:hidden"
    >
      <BashRuns />
      <LiveStatusRow />
    </div>
  );
}
