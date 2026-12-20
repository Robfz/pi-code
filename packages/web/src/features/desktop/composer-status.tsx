import { DotSep } from "@/components/dot-sep";
import { useOpenSheet } from "@/features/conversation/action-sheets";
import { ContextMeter } from "@/features/conversation/context-meter";
import { formatCost } from "@/lib/time";
import { useConversation } from "@/store/context";
import { selectSubagentSpend } from "@/store/selectors";

/**
 * The desktop composer card's status (mockup `.status`), after the attach button: "42% context"
 * with the context meter, then the cost (with `(sa $x)` once the conversation has a `spawn` call).
 * It opens the stats sheet. It keeps its width as the row narrows: the model chip after it
 * truncates first.
 */
export function ComposerStatus() {
  const ready = useConversation((s) => s.hydrated && s.agent.status === "ready");
  const percent = useConversation((s) => s.stats?.contextUsage?.percent);
  const cost = useConversation((s) => s.stats?.cost);
  const subagentSpend = useConversation(selectSubagentSpend);
  const openSheet = useOpenSheet();
  const known = percent !== null && percent !== undefined;
  const spend = subagentSpend === undefined ? "" : `, subagents ${formatCost(subagentSpend)}`;
  return (
    <button
      type="button"
      data-testid="composer-status"
      aria-label={`Session stats: ${known ? `${Math.round(percent)}% context` : "context unknown"}${cost === undefined ? "" : `, cost ${formatCost(cost)}${spend}`}`}
      title={known ? `Context ${Math.round(percent)}%` : "Context usage unknown"}
      disabled={!ready}
      onClick={() => openSheet("stats")}
      className="flex h-8 items-center gap-2 rounded-full px-1 text-micro whitespace-nowrap text-muted-foreground tabular-nums outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/50 disabled:pointer-events-none"
    >
      <span>{known ? `${Math.round(percent)}% context` : "Context ?"}</span>
      {known && <ContextMeter percent={percent} />}
      {cost !== undefined && (
        <>
          <DotSep />
          <span>
            {formatCost(cost)}
            {subagentSpend !== undefined && ` (sa ${formatCost(subagentSpend)})`}
          </span>
        </>
      )}
    </button>
  );
}
