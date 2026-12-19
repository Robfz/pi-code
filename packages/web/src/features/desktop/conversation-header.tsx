import { FolderIcon, GitBranchIcon, GitCompareIcon } from "lucide-react";
import { DotSep as Sep } from "@/components/dot-sep";
import { WorkingDots } from "@/components/working-dots";
import { UncommittedDot } from "@/features/conversation/context-meter";
import {
  useConversationAgent,
  useConversationTitle,
} from "@/features/conversation/use-conversation-agent";
import { useConversationPlace } from "@/features/conversation/use-conversation-place";
import { useChangesDiff } from "@/features/review/changes-view";
import { REVIEW_PANE_ID, usePaneOpen, useReviewStore } from "@/features/review/review-state";
import { type AgentStatusKind, agentStatus } from "@/lib/agent-status";
import { cn } from "@/lib/utils";
import { useConversation } from "@/store/context";
import { selectWorking } from "@/store/selectors";
import { PanelHeader, PanelTitle } from "./desktop-panel";
import { SessionMenu } from "./session-menu";

export type RunStatus = { tone: "working" | "input" | "failed"; text: string };

/**
 * The header's run status for the conversation's status (`agentStatus` with its live run as
 * Working, so Needs input wins over a running run): "Waiting for you", "Working" or "Failed";
 * nothing otherwise.
 */
export function runStatus(status: AgentStatusKind): RunStatus | undefined {
  if (status === "input") return { tone: "input", text: "Waiting for you" };
  if (status === "working") return { tone: "working", text: "Working" };
  if (status === "failed") return { tone: "failed", text: "Failed" };
  return undefined;
}

/**
 * The Review toggle (mockup `.chip[data-review-toggle]`): "Review" with the changed files' count
 * while the pane is open (the diff refetched on every git refresh meanwhile), else a muted dot
 * while the working tree is dirty; accent-soft while the pane is open. It opens the pane on its
 * stored tab and closes it; the pane's Close returns focus here.
 */
function ReviewToggle({ agentId }: { agentId: string }) {
  const open = usePaneOpen(agentId);
  const diff = useChangesDiff(agentId, { fetch: open });
  const files = open ? diff.entries?.length : undefined;
  const dirty = useConversation((s) => s.gitStatus?.dirty === true);
  return (
    <button
      type="button"
      aria-pressed={open}
      aria-controls={REVIEW_PANE_ID}
      aria-label={`Review${files ? `, ${files} changed ${files === 1 ? "file" : "files"}` : dirty ? ", uncommitted changes" : ""}`}
      title="Review changes"
      onClick={() => useReviewStore.getState().togglePane(agentId)}
      className={cn(
        "flex h-(--btn) shrink-0 items-center gap-2 rounded-full px-4 text-sm outline-none transition-colors duration-(--t-fast) focus-visible:ring-2 focus-visible:ring-ring/50",
        open
          ? "bg-brand-soft text-brand-text"
          : "bg-chip text-subtle-foreground hover:bg-[color-mix(in_oklab,var(--chip),var(--foreground)_6%)]",
      )}
    >
      <GitCompareIcon
        aria-hidden
        className={cn("size-(--ic-meta)", open ? "text-brand-text" : "text-muted-foreground")}
      />
      Review
      {files !== undefined && files > 0 ? (
        <b
          data-testid="review-count"
          className={cn("font-semibold tabular-nums", !open && "text-foreground")}
        >
          {files}
        </b>
      ) : (
        dirty && (
          <span data-testid="pane-dirty" className="size-1.5 rounded-full bg-muted-foreground" />
        )
      )}
    </button>
  );
}

/**
 * The desktop conversation header (mockup screen E, `.ds-head`), 60px like the review pane's: the
 * title (the page's heading, first to truncate) on the transcript column's left edge, the run
 * status (`runStatus`), then folder · branch with a muted dot while the working tree is dirty
 * (the folder left out while the pane is open); at the right end the Review toggle and ⋮
 * (`SessionMenu`). `inert` while a scoped sheet covers the column.
 */
export function DesktopConversationHeader({ inert }: { inert?: boolean | undefined }) {
  const agentId = useConversation((s) => s.agentId);
  const conversation = useConversationAgent();
  const title = useConversationTitle(conversation.session);
  const place = useConversationPlace(conversation);
  const working = useConversation(selectWorking);
  const dirty = useConversation((s) => s.gitStatus?.dirty === true);
  const paneOpen = usePaneOpen(agentId);
  const status = runStatus(agentStatus(conversation.agent, working));
  return (
    <PanelHeader
      inert={inert}
      className="[--titlebar-pad-left:calc(max(0px,(100%-46rem)/2)+1.5rem)]"
    >
      <PanelTitle>{title}</PanelTitle>
      {status && (
        <span
          data-testid="run-status"
          data-tone={status.tone}
          className={cn(
            "flex shrink-0 items-center gap-2 text-meta whitespace-nowrap",
            status.tone === "working" && "text-muted-foreground",
            status.tone === "input" && "font-medium text-status-input-text",
            status.tone === "failed" && "font-medium text-status-error-text",
          )}
        >
          {status.tone === "working" && <WorkingDots />}
          {status.text}
        </span>
      )}
      {(place.repo !== undefined || place.branch !== undefined) && (
        <span
          data-testid="header-place"
          className="flex min-w-0 shrink-[0.2] items-center gap-2 overflow-hidden text-meta whitespace-nowrap text-muted-foreground"
        >
          {place.repo !== undefined && !paneOpen && (
            <span className="flex min-w-0 items-center gap-2" title={conversation.agent.cwd}>
              <FolderIcon aria-hidden className="size-(--ic-meta) shrink-0 text-faint-foreground" />
              <span className="truncate">{place.repo}</span>
            </span>
          )}
          {place.repo !== undefined && !paneOpen && place.branch !== undefined && <Sep />}
          {place.branch !== undefined && (
            <span data-testid="header-branch" className="flex min-w-0 items-center gap-2">
              <GitBranchIcon
                aria-hidden
                className="size-(--ic-meta) shrink-0 text-faint-foreground"
              />
              <span className="truncate">{place.branch}</span>
              {dirty && <UncommittedDot />}
            </span>
          )}
        </span>
      )}
      <span className="flex-1" />
      <ReviewToggle agentId={agentId} />
      <span className="-ml-2 flex">
        <SessionMenu />
      </span>
    </PanelHeader>
  );
}
