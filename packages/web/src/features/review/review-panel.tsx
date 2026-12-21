/**
 * The review panel (`docs/design/07-code-review.md`, "Review panel"): one strip of tabs (Changes
 * and Files, plus Tree in the desktop pane, then a tab per open or opening PR,
 * `docs/design/10-pr-review.md`), diff text size buttons, Refresh for the Changes, Files and PR
 * tabs (a PR's re-fetches and re-pins it), and the active tab's view. The desktop pane and the
 * phone page host it, each laying out the header and adding its own controls to it (`header`,
 * `trailing`); both show the tabs as a segmented control (`SEGMENTED_TABS`).
 */

import type { PrAttachment } from "@pi-code/protocol";
import { type QueryKey, useIsFetching, useMutation, useQueryClient } from "@tanstack/react-query";
import { LoaderIcon, RefreshCwIcon, XIcon } from "lucide-react";
import type { ReactNode } from "react";
import { toast } from "sonner";
import { DiffFontSizeControl } from "@/components/diff";
import { Button } from "@/components/ui/button";
import { Skeleton } from "@/components/ui/skeleton";
import { TreeView } from "@/features/tree/tree-view";
import { closePr, errorMessage, refreshPr } from "@/lib/api";
import { queryKeys } from "@/lib/query-client";
import { cn } from "@/lib/utils";
import { useConversation } from "@/store/context";
import { ChangesView, Loading } from "./changes-view";
import { FilesView } from "./files-view";
import { PR_STATE, useConversationPrs } from "./pr";
import { PrView } from "./pr-view";
import {
  prNumberOf,
  prTab,
  type ReviewTab,
  type StaticTab,
  TAB_LABEL,
  tabOf,
  useReview,
  useReviewStore,
} from "./review-state";

/**
 * The queries the Refresh button refetches, per static tab; the tree follows the live store. A
 * PR tab's Refresh re-pins the PR instead: its diff is fixed by the pins.
 */
function tabQueries(agentId: string, tab: StaticTab): QueryKey[] {
  switch (tab) {
    case "changes":
      return [queryKeys.gitDiffs(agentId), queryKeys.gitBranches(agentId)];
    case "files":
      return [queryKeys.fileContents(agentId), queryKeys.fileSearches(agentId)];
    case "tree":
      return [];
  }
}

/**
 * Whether the conversation's cwd is in a git work tree: only a git status read as null means
 * it isn't, so a status not read yet (or whose reads failed) counts as a repository.
 */
function useInRepo(): boolean {
  return useConversation((s) => s.gitStatus !== null);
}

/**
 * A PR's tab: `#N` in its state's colour, its title as the tooltip, and a close button that closes
 * the PR. `pr` is undefined while the PR is being opened, which a spinner shows. `className`
 * replaces its own look, styling the selected tab through `data-selected`.
 */
function PrTabButton({
  agentId,
  number,
  pr,
  selected,
  className,
}: {
  agentId: string;
  number: number;
  pr: PrAttachment | undefined;
  selected: boolean;
  className?: string | undefined;
}) {
  const close = useMutation({
    mutationFn: () => closePr(agentId, number),
    onSuccess: () => useReviewStore.getState().leaveTab(agentId, prTab(number)),
    onError: (error) => toast.error(`Couldn't close #${number}: ${errorMessage(error)}`),
  });
  return (
    <div
      data-selected={selected}
      className={cn(
        "flex h-7 shrink-0 items-center rounded-md",
        className ?? (selected ? "bg-secondary text-secondary-foreground" : "hover:bg-muted"),
      )}
    >
      <button
        type="button"
        role="tab"
        aria-selected={selected}
        title={pr?.title}
        onClick={() => useReviewStore.getState().setTab(agentId, prTab(number))}
        className={cn(
          "h-full rounded-[inherit] pr-1 pl-2.5 font-mono text-[0.8rem] outline-none focus-visible:ring-2 focus-visible:ring-ring/50",
          pr && PR_STATE[pr.state].text,
        )}
      >
        #{number}
        {pr === undefined && (
          <LoaderIcon aria-hidden className="ml-1 inline size-3 animate-spin align-[-0.125em]" />
        )}
      </button>
      <Button
        variant="ghost"
        size="icon-xs"
        aria-label={`Close #${number}`}
        disabled={close.isPending}
        onClick={() => close.mutate()}
        className="mr-0.5 text-muted-foreground"
      >
        <XIcon />
      </Button>
    </div>
  );
}

/** An opening PR's tab: its header and diff loading. */
function PrOpening() {
  return (
    <div data-testid="pr-opening" aria-busy="true" className="flex flex-col">
      <div className="flex h-9 items-center gap-2 border-b px-3">
        <Skeleton className="h-3.5 w-2/3" />
      </div>
      <Loading />
    </div>
  );
}

/**
 * The tabs as a segmented control (mockup `.seg`, the phone review page's and the desktop pane's):
 * a tinted track with the selected tab raised.
 */
export const SEGMENTED_TABS = {
  tabList: "no-scrollbar mr-auto gap-0.5 rounded-full bg-chip p-1",
  tab: "h-8 rounded-full px-3 text-meta font-normal text-muted-foreground hover:bg-transparent hover:text-foreground aria-selected:bg-popover aria-selected:text-foreground aria-selected:shadow-[0_1px_3px_oklch(0_0_0/0.18)]",
  prTab:
    "h-8 rounded-full text-muted-foreground data-[selected=true]:bg-popover data-[selected=true]:shadow-[0_1px_3px_oklch(0_0_0/0.18)]",
};

export function ReviewPanel({
  agentId,
  tabs,
  trailing,
  header,
  classNames,
  onAdded,
  className,
}: {
  agentId: string;
  /** The tabs offered, in order (`paneTabs`, `pageTabs`); the one shown is `tabOf`'s. */
  tabs: readonly ReviewTab[];
  /** Header controls after Refresh. */
  trailing?: ReactNode;
  /** Lays out the header around the tabs and their controls. */
  header(controls: ReactNode): ReactNode;
  /** A host's own look for the tab list, its static and PR tabs, and the tab panel. */
  classNames?: { tabList?: string; tab?: string; prTab?: string; panel?: string };
  /** After a reference is inserted. */
  onAdded?(): void;
  className?: string;
}) {
  const inRepo = useInRepo();
  const tab = tabOf(useReview(agentId), tabs, inRepo);
  const prs = useConversationPrs();
  const prNumber = prNumberOf(tab);
  const pr = prNumber === undefined ? undefined : prs.find((p) => p.number === prNumber);
  const queryClient = useQueryClient();
  const queries = prNumber === undefined ? tabQueries(agentId, tab as StaticTab) : [];
  const fetching =
    useIsFetching({
      predicate: (query) =>
        queries.some((key) => key.every((part, i) => query.queryKey[i] === part)),
    }) > 0;
  const prRefresh = useMutation({
    mutationFn: (number: number) => refreshPr(agentId, number),
    onError: (error) => toast.error(`Couldn't refresh the PR: ${errorMessage(error)}`),
  });
  const busy = fetching || (prRefresh.isPending && prRefresh.variables === prNumber);
  const refresh = () => {
    if (prNumber !== undefined) prRefresh.mutate(prNumber);
    for (const queryKey of queries) void queryClient.refetchQueries({ queryKey, type: "active" });
  };

  const controls = (
    <>
      <div
        role="tablist"
        aria-label="Review"
        className={cn(
          "flex min-w-0 items-center overflow-x-auto",
          classNames?.tabList ?? "flex-1 gap-1",
        )}
      >
        {tabs.map((value) => {
          const number = prNumberOf(value);
          if (number !== undefined) {
            return (
              <PrTabButton
                key={value}
                agentId={agentId}
                number={number}
                pr={prs.find((p) => p.number === number)}
                selected={tab === value}
                className={classNames?.prTab}
              />
            );
          }
          // Disabled through `aria-disabled` rather than `disabled`, which would hide the title.
          const disabled = value === "changes" && !inRepo;
          return (
            <Button
              key={value}
              role="tab"
              aria-selected={tab === value}
              aria-disabled={disabled || undefined}
              title={disabled ? "Not a git repository" : undefined}
              variant={tab === value ? "secondary" : "ghost"}
              size="sm"
              className={cn(
                "shrink-0 aria-disabled:cursor-default aria-disabled:opacity-50 aria-disabled:hover:bg-transparent aria-disabled:hover:text-muted-foreground",
                classNames?.tab,
              )}
              onClick={() => {
                if (!disabled) useReviewStore.getState().setTab(agentId, value);
              }}
            >
              {TAB_LABEL[value as StaticTab]}
            </Button>
          );
        })}
      </div>
      {tab !== "tree" && <DiffFontSizeControl />}
      {(queries.length > 0 || prNumber !== undefined) && (
        <Button
          variant="ghost"
          size="icon"
          aria-label="Refresh"
          disabled={busy || agentId === "" || (prNumber !== undefined && pr === undefined)}
          onClick={refresh}
        >
          <RefreshCwIcon className={cn(busy && "animate-spin")} />
        </Button>
      )}
      {trailing}
    </>
  );

  return (
    <div className={cn("flex flex-col", className)}>
      {header(controls)}
      {/* `relative` so absolutely positioned descendants (`sr-only` labels) are clipped here
          instead of overflowing the document. */}
      <div
        role="tabpanel"
        className={cn("relative flex min-h-0 flex-1 flex-col overflow-y-auto", classNames?.panel)}
      >
        {tab === "changes" && (
          <div className="pb-6">
            <ChangesView agentId={agentId} {...(onAdded && { onAdded })} />
          </div>
        )}
        {tab === "files" && (
          <div className="flex flex-col px-2 pt-3 pb-6">
            <FilesView agentId={agentId} {...(onAdded && { onAdded })} />
          </div>
        )}
        {tab === "tree" && <TreeView />}
        {pr !== undefined && (
          <div className="pb-6">
            <PrView key={pr.number} agentId={agentId} pr={pr} {...(onAdded && { onAdded })} />
          </div>
        )}
        {prNumber !== undefined && pr === undefined && <PrOpening />}
      </div>
    </div>
  );
}
