/**
 * A PR file's diff with the full text of both sides (`DiffViewer`'s `fullText`), read at the PR's
 * pinned commits: Shiki highlights each side with its whole file as context, and the unchanged
 * lines around the hunks expand. The diff waits behind a placeholder until the text is read, and
 * the viewer holds the same placeholder until it's highlighted, so the diff lays out once.
 */

import type { GitFileDiff, PrAttachment } from "@pi-code/protocol";
import { useMemo } from "react";
import { DiffPlaceholder, isLargePatch, parsePatch, placeholderRows } from "@/components/diff";
import { useConversation } from "@/store/context";
import { useFileContent } from "./file-content";
import { SelectableDiff, type SelectableDiffProps } from "./selectable-diff";

/** The commits a PR's diff is between. */
export type PrPins = Pick<PrAttachment, "baseSha" | "headSha">;

type PrFullText =
  | { status: "loading" }
  | { status: "ready"; fullText: { old: string; new: string } }
  | { status: "unavailable" };

/** One side's text: `""` when not read, `undefined` while loading, `null` when not text. */
function useSideText(
  agentId: string,
  path: string,
  rev: string,
  read: boolean,
): string | null | undefined {
  const query = useFileContent(agentId, path, rev, { enabled: read });
  if (!read) return "";
  if (query.isPending) return undefined;
  return query.data?.content ?? null;
}

/**
 * The full old and new text of `file` in the diff between `pins`: the old side at `oldPath` in
 * the base, the new side in the head; an added file's old side and a deleted file's new side are
 * empty. Unavailable without `read`, and when a side isn't readable text (binary, too large, an
 * error such as a submodule's path).
 */
function usePrFullText(
  agentId: string,
  file: GitFileDiff,
  pins: PrPins,
  read: boolean,
): PrFullText {
  const old = useSideText(
    agentId,
    file.oldPath ?? file.path,
    pins.baseSha,
    read && file.status !== "added",
  );
  const neu = useSideText(agentId, file.path, pins.headSha, read && file.status !== "deleted");
  // A stable object: a new one lays the memoized viewer out and highlights it again.
  const fullText = useMemo(
    () => (typeof old === "string" && typeof neu === "string" ? { old, new: neu } : undefined),
    [old, neu],
  );
  if (!read || old === null || neu === null) return { status: "unavailable" };
  if (!fullText) return { status: "loading" };
  return { status: "ready", fullText };
}

/** A PR file's diff: a placeholder while its full text loads, then the diff, with it if read. */
export function PrFileDiff({
  file,
  pins,
  ...diff
}: SelectableDiffProps & { file: GitFileDiff; pins: PrPins }) {
  const agentId = useConversation((s) => s.agentId);
  const parsed = useMemo(() => parsePatch(diff.patch), [diff.patch]);
  // A patch without hunks (a mode change, a pure rename) has no lines to expand, and the viewer
  // holds a large one behind "Show anyway": neither is worth reading the files for up front.
  const read = parsed.hunks.length > 0 && !isLargePatch(diff.patch, parsed);
  const text = usePrFullText(agentId, file, pins, read);
  if (text.status === "loading") return <DiffPlaceholder rows={placeholderRows(parsed)} />;
  return <SelectableDiff {...diff} {...(text.status === "ready" && { fullText: text.fullText })} />;
}
