import { FolderIcon, GitBranchIcon } from "lucide-react";
import { baseName } from "@/lib/content";
import { formatCost } from "@/lib/time";
import { cn } from "@/lib/utils";
import { useConversation } from "@/store/context";
import { selectSubagentSpend } from "@/store/selectors";
import { useOpenSheet } from "./action-sheets";
import { StatusChips } from "./extension-ui";

export const CONTEXT_CELLS = 5;

/** Filled cells of the context bar for a usage percentage (null → unknown, 0 cells). */
export function contextCells(percent: number | null | undefined): number {
  if (percent === null || percent === undefined || !Number.isFinite(percent)) return 0;
  return Math.max(0, Math.min(CONTEXT_CELLS, Math.ceil(percent / (100 / CONTEXT_CELLS))));
}

/**
 * A context meter's fill for a usage percentage: neutral, red from 80%. Amber is kept for "needs
 * input".
 */
export function contextTone(percent: number | null | undefined): string {
  return percent !== null && percent !== undefined && percent >= 80
    ? "bg-status-error"
    : "bg-muted-foreground";
}

/** Marks a branch with uncommitted changes: a muted dot, as amber is kept for "needs input". */
export function UncommittedDot() {
  return (
    <span
      data-testid="status-dirty"
      role="img"
      aria-label="uncommitted changes"
      title="Uncommitted changes"
      className="size-1.5 shrink-0 rounded-full bg-muted-foreground"
    />
  );
}

function ContextBar({ percent }: { percent: number | null | undefined }) {
  const filled = contextCells(percent);
  const known = percent !== null && percent !== undefined;
  const tone = contextTone(percent);
  return (
    <span
      data-testid="context-bar"
      data-filled={filled}
      className="flex items-center gap-1.5"
      title={known ? `Context ${Math.round(percent)}%` : "Context usage unknown"}
    >
      <span className="flex gap-1">
        {Array.from({ length: CONTEXT_CELLS }, (_, i) => (
          <span
            // biome-ignore lint/suspicious/noArrayIndexKey: fixed cells
            key={i}
            data-cell={i < filled ? "filled" : "empty"}
            className={cn("size-2 rounded-full", i < filled ? tone : "bg-input")}
          />
        ))}
      </span>
      <span>{known ? `${Math.round(percent)}%` : "?"}</span>
    </span>
  );
}

const itemButton =
  "inline-flex min-w-0 shrink-0 items-center rounded px-0.5 hover:text-foreground focus-visible:outline-1 focus-visible:outline-ring disabled:pointer-events-none";

/**
 * One line under the desktop composer (`docs/design/09-ui-overhaul.md`, "Status bar"): folder,
 * branch + dirty dot, then on the right the context bar with its percentage and the cost (with
 * `(sa $x)` subagent spend once the conversation has a `spawn` call); extension `setStatus` chips
 * below. The context bar and cost open the stats sheet. Phones show the same in the session
 * sheet.
 */
export function StatusBar() {
  const ready = useConversation((s) => s.hydrated && s.agent.status === "ready");
  const cwd = useConversation((s) => s.agent.cwd);
  const git = useConversation((s) => s.gitStatus);
  const percent = useConversation((s) => s.stats?.contextUsage?.percent);
  const cost = useConversation((s) => s.stats?.cost);
  const subagentSpend = useConversation(selectSubagentSpend);
  const openSheet = useOpenSheet();

  return (
    <div className="flex flex-col gap-1">
      <div
        data-testid="status-bar"
        className="flex h-8 min-w-0 items-center gap-3 px-1.5 text-xs whitespace-nowrap text-faint-foreground tabular-nums"
      >
        {cwd !== "" && (
          <span
            data-testid="status-folder"
            className="flex min-w-0 items-center gap-1.5"
            title={cwd}
          >
            <FolderIcon className="size-3 shrink-0" />
            <span className="max-w-48 truncate">{baseName(cwd)}</span>
          </span>
        )}
        {git?.branch && (
          <span data-testid="status-branch" className="flex min-w-0 items-center gap-1.5">
            <GitBranchIcon className="size-3 shrink-0" />
            <span className="truncate font-mono text-micro text-muted-foreground">
              {git.branch}
            </span>
            {git.dirty && <UncommittedDot />}
          </span>
        )}
        <button
          type="button"
          className={cn(itemButton, "ml-auto")}
          aria-label="Session stats"
          disabled={!ready}
          onClick={() => openSheet("stats")}
        >
          <ContextBar percent={percent} />
        </button>
        {cost !== undefined && (
          <button
            type="button"
            className={itemButton}
            aria-label={`Cost ${formatCost(cost)}${subagentSpend === undefined ? "" : `, subagents ${formatCost(subagentSpend)}`}`}
            disabled={!ready}
            onClick={() => openSheet("stats")}
          >
            {formatCost(cost)}
            {subagentSpend !== undefined && ` (sa ${formatCost(subagentSpend)})`}
          </button>
        )}
      </div>
      <StatusChips />
    </div>
  );
}
