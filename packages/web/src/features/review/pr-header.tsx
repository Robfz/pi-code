import type { PrAttachment } from "@pi-code/protocol";
import { useMutation } from "@tanstack/react-query";
import { ExternalLinkIcon, LoaderIcon } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { errorMessage, refreshPr } from "@/lib/api";
import { cn } from "@/lib/utils";
import { isOutdated, PR_STATE } from "./pr";

/**
 * A PR tab's header line (`docs/design/10-pr-review.md`, "PR tab"): the state's icon, `#N title`,
 * the number linking to the PR, a state chip, both in the state's colour, "Outdated · Refresh" while the PR has
 * pushes newer than the pinned head, and a link to the PR on GitHub. Refresh re-pins the PR; the
 * agent is told nothing. It sticks to the top of the panel's scroll area, above the files' headers.
 */
export function PrHeader({ agentId, pr }: { agentId: string; pr: PrAttachment }) {
  const refresh = useMutation({
    mutationFn: () => refreshPr(agentId, pr.number),
    onError: (error) => toast.error(`Couldn't refresh the PR: ${errorMessage(error)}`),
  });
  const state = PR_STATE[pr.state];
  return (
    <div
      data-testid="pr-header"
      className="sticky top-0 z-30 flex h-9 items-center gap-2 border-b bg-background px-3 text-xs"
    >
      <state.icon aria-hidden className={cn("size-3.5 shrink-0", state.text)} />
      <p className="min-w-0 flex-1 truncate">
        <a
          href={pr.url}
          target="_blank"
          rel="noreferrer"
          className="font-mono text-link hover:underline"
        >
          #{pr.number}
        </a>{" "}
        <span title={pr.title}>{pr.title}</span>
      </p>
      <span className={cn("shrink-0 rounded-md px-1.5 py-0.5", state.text, state.tint)}>
        {state.label}
      </span>
      {isOutdated(pr) && (
        <span className="flex shrink-0 items-center gap-1 text-muted-foreground">
          Outdated ·
          <Button
            size="xs"
            variant="link"
            disabled={refresh.isPending}
            onClick={() => refresh.mutate()}
            className="h-auto px-0"
          >
            {refresh.isPending && <LoaderIcon className="animate-spin" />}
            Refresh
          </Button>
        </span>
      )}
      <a
        href={pr.url}
        target="_blank"
        rel="noreferrer"
        aria-label="Open on GitHub"
        title="Open on GitHub"
        className="shrink-0 text-muted-foreground hover:text-foreground"
      >
        <ExternalLinkIcon className="size-3.5" />
      </a>
    </div>
  );
}
