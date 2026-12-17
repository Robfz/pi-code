/** A project file's content (`GET …/files/content`), for the Files tab's viewer and PR diffs. */

import { useQuery } from "@tanstack/react-query";
import { getFileContent } from "@/lib/api";
import { queryKeys } from "@/lib/query-client";
import { retryServerErrors } from "./query-states";

/**
 * The working-tree copy of `path` (refetched on every mount), or its content in commit `rev`
 * (never stale: a commit's content doesn't change). Not fetched while `enabled` is false.
 */
export function useFileContent(
  agentId: string,
  path: string,
  rev?: string,
  { enabled = true }: { enabled?: boolean } = {},
) {
  return useQuery({
    enabled,
    queryKey: queryKeys.fileContent(agentId, path, rev),
    queryFn: ({ client, queryKey }) =>
      getFileContent(agentId, path, rev, client.getQueryData(queryKey)),
    staleTime: rev === undefined ? 0 : Number.POSITIVE_INFINITY,
    refetchOnWindowFocus: false,
    retry: retryServerErrors,
  });
}
