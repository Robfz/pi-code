/**
 * A PR tab (`docs/design/10-pr-review.md`, "PR tab"): the header (`PrHeader`), the title and the
 * description as Markdown, then the diff between the PR's pinned commits, rendered like the
 * Changes tab's files, each with its file's full text (`PrFileDiff`). Its lines send references
 * named by the pinned commits.
 */

import type { PrAttachment } from "@pi-code/protocol";
import { useQuery } from "@tanstack/react-query";
import { GitPullRequestIcon } from "lucide-react";
import { type ReactNode, useMemo } from "react";
import { EmptyState } from "@/components/empty-state";
import { Markdown } from "@/components/markdown";
import { getGitDiff, isApiRequestError } from "@/lib/api";
import { queryKeys } from "@/lib/query-client";
import { FileStack, fileEntries, Loading, Totals } from "./changes-view";
import { PrHeader } from "./pr-header";
import { LoadError, NotARepo, retryServerErrors } from "./query-states";

function Description({ pr }: { pr: PrAttachment }) {
  return (
    <section aria-label="Description" className="flex flex-col gap-2 border-b px-3 py-3">
      <h2 className="text-base font-semibold break-words">{pr.title}</h2>
      {pr.body.trim() === "" ? (
        <p className="text-sm text-muted-foreground">No description</p>
      ) : (
        <Markdown text={pr.body} className="text-sm" />
      )}
    </section>
  );
}

export function PrView({
  agentId,
  pr,
  onAdded,
}: {
  agentId: string;
  pr: PrAttachment;
  onAdded?(): void;
}) {
  const diff = useQuery({
    queryKey: queryKeys.prDiff(agentId, pr.number, pr.baseSha, pr.headSha),
    queryFn: ({ client, queryKey }) =>
      getGitDiff(agentId, { pr: pr.number }, client.getQueryData(queryKey)),
    // The pinned commits' diff never changes; new pins make a new query.
    staleTime: Number.POSITIVE_INFINITY,
    refetchOnWindowFocus: false,
    retry: retryServerErrors,
  });
  const entries = useMemo(() => diff.data && fileEntries(diff.data), [diff.data]);

  let body: ReactNode;
  if (isApiRequestError(diff.error, "not_a_git_repo")) body = <NotARepo />;
  else if (diff.isPending) body = <Loading />;
  else if (diff.isError) {
    body = (
      <div className="p-3">
        <LoadError what="the diff" error={diff.error} onRetry={() => void diff.refetch()} />
      </div>
    );
  } else if (!entries || entries.length === 0) {
    body = <EmptyState icon={<GitPullRequestIcon />} title="No changes in this PR" />;
  } else {
    body = (
      <>
        <div className="flex px-3 py-2">
          <Totals entries={entries} />
        </div>
        <FileStack
          key={`${pr.baseSha}..${pr.headSha}`}
          entries={entries}
          response={diff.data}
          pins={pr}
          {...(onAdded && { onAdded })}
        />
      </>
    );
  }

  return (
    <div className="flex flex-col">
      <PrHeader agentId={agentId} pr={pr} />
      <Description pr={pr} />
      {body}
    </div>
  );
}
