/**
 * Renderers for pi's `edit` and `write` tools: `+n −m` from the edit's `details.patch`, written
 * content as an all-added patch. A finished call shows as a diff card (`DiffCard`): the file's
 * name and counts over a preview of the patch. Selected lines become references to the tool's
 * path as shown, never versioned (`docs/design/07-code-review.md`).
 */

import type { EditToolDetails } from "@pi-code/protocol";
import { ChevronRightIcon, FilePenIcon, FilePlusIcon, type LucideIcon } from "lucide-react";
import { type ComponentProps, useLayoutEffect, useMemo, useRef, useState } from "react";
import { ROW_INTERACTION } from "@/components/collapsible-row";
import { allAddedPatch, countPatchLines, parsePatch, previewPatch } from "@/components/diff";
import { useLineSelection } from "@/features/review/line-selection";
import { SelectableDiff } from "@/features/review/selectable-diff";
import { lineCount, toolResultText } from "@/lib/content";
import { cwdRelative, splitPath } from "@/lib/paths";
import { useNearViewport } from "@/lib/use-near-viewport";
import { cn } from "@/lib/utils";
import { useConversationCwd } from "@/store/context";
import { useRowOpen, useUiPrefs } from "@/store/ui-prefs";
import {
  argPath,
  asRecord,
  ErrorOutput,
  isActive,
  Notice,
  Pending,
  plural,
  statusVerb,
  str,
} from "./common";
import {
  registerToolRenderer,
  type ToolDiff,
  type ToolLabel,
  type ToolRenderer,
  type ToolRendererProps,
} from "./registry";

/** Patches up to this many lines show whole; longer ones show their first `PREVIEW_LINES`. */
export const PREVIEW_MAX_LINES = 12;
export const PREVIEW_LINES = 8;

function editPatch(result: ToolRendererProps["result"]): string | undefined {
  const patch = (result?.details as Partial<EditToolDetails> | undefined)?.patch;
  return typeof patch === "string" && patch !== "" ? patch : undefined;
}

/**
 * A tool diff whose selections reference `path` (the tool's argument), made cwd-relative.
 * `selectionKey`: see `SelectableDiff`.
 */
function ToolDiffView({
  patch,
  path,
  selectionKey,
}: {
  patch: string;
  path: string;
  selectionKey?: string;
}) {
  const refPath = cwdRelative(path, useConversationCwd());
  return (
    <SelectableDiff
      patch={patch}
      selectionKey={selectionKey}
      fileName={path}
      flush
      toReference={({ start, end }) => ({ path: refPath, start, end })}
    />
  );
}

/** `+n −m`: green and red, as everywhere inside diff and file cards. */
export function DiffCounts({
  additions,
  deletions,
  className,
}: {
  additions: number;
  deletions: number;
  className?: string;
}) {
  return (
    <span
      data-slot="diff-counts"
      className={cn("inline-flex shrink-0 gap-1 font-mono text-micro tabular-nums", className)}
    >
      {additions > 0 && <span className="font-medium text-diff-add-text">+{additions}</span>}
      {deletions > 0 && <span className="font-medium text-diff-del-text">−{deletions}</span>}
    </span>
  );
}

/**
 * A finished edit or write (`docs/design/09-ui-overhaul.md`, "Diff cards"): a 16px-radius card,
 * its header the file's icon, name, directory and counts, over the patch. A long patch shows its
 * first lines and a "Show full diff" row that opens the rest in place (open from the start in
 * Detailed). A transcript holds one card per edit, so the patch is mounted only while the card is
 * near the view (or holds the pending line selection); otherwise a block of its last height, or
 * about its height before it first mounts, stands in.
 */
export function DiffCard({
  icon: Icon,
  diff,
  className,
  ...rest
}: { icon: LucideIcon; diff: ToolDiff } & ComponentProps<"div">) {
  const { base, dir } = splitPath(cwdRelative(diff.path, useConversationCwd()));
  const parsed = useMemo(() => parsePatch(diff.patch, diff.path), [diff.patch, diff.path]);
  const long = parsed.lineCount > PREVIEW_MAX_LINES;
  const [full, setFull] = useRowOpen((density) => density === "detailed");
  const preview = long && !full;
  const shown = useMemo(
    () => (preview ? previewPatch(diff.patch, PREVIEW_LINES) : diff.patch),
    [preview, diff.patch],
  );
  const ref = useRef<HTMLDivElement>(null);
  const bodyRef = useRef<HTMLDivElement>(null);
  const near = useNearViewport(ref);
  // Unmounting a diff clears the selection pending in it.
  const selecting = useLineSelection((s) => s.pending !== null);
  const [mounted, setMounted] = useState(near);
  const [measured, setMeasured] = useState<{ patch: string; height: number }>();
  if (near && !mounted) setMounted(true);
  useLayoutEffect(() => {
    if (near || !mounted || selecting) return;
    const height = bodyRef.current?.offsetHeight;
    if (height !== undefined) setMeasured({ patch: shown, height });
    setMounted(false);
  }, [near, mounted, selecting, shown]);
  const fontSize = useUiPrefs((s) => s.diffFontSize);
  const shownParsed = useMemo(
    () => (preview ? parsePatch(shown) : parsed),
    [preview, shown, parsed],
  );
  const placeholderHeight =
    measured?.patch === shown
      ? measured.height
      : (shownParsed.lineCount + shownParsed.hunkCount) * fontSize * 1.5;
  return (
    <div
      {...rest}
      ref={ref}
      data-slot="diff-card"
      className={cn("min-w-0 overflow-clip rounded-16 bg-fill", className)}
    >
      <div className="flex min-h-(--row-1) min-w-0 items-center gap-3 px-(--inset) text-sm">
        <Icon aria-hidden className="size-(--ic-row) shrink-0 text-muted-foreground" />
        <span className="flex min-w-0 flex-1 items-baseline gap-2 overflow-hidden whitespace-nowrap">
          <span
            data-slot="row-target"
            title={diff.path}
            className="min-w-0 shrink-0 truncate font-mono text-mono font-medium text-foreground"
          >
            {base}
          </span>
          {dir && <span className="min-w-0 truncate text-micro text-faint-foreground">{dir}</span>}
        </span>
        <DiffCounts additions={parsed.additions} deletions={parsed.deletions} />
      </div>
      {mounted ? (
        <div ref={bodyRef}>
          <ToolDiffView patch={shown} path={diff.path} selectionKey={diff.patch} />
        </div>
      ) : (
        <div data-slot="diff-placeholder" style={{ height: placeholderHeight }} />
      )}
      {long && (
        <button
          type="button"
          aria-expanded={full}
          onClick={() => setFull(!full)}
          className={cn(
            "flex min-h-(--row-1) w-full items-center gap-2 pr-(--inset) pl-(--label-col) text-left text-meta text-muted-foreground",
            ROW_INTERACTION,
            "focus-visible:ring-inset",
          )}
        >
          <span className="flex-1">{full ? "Show less" : "Show full diff"}</span>
          {!full && (
            <span className="text-faint-foreground tabular-nums">
              {plural(parsed.lineCount, "line", "lines")}
            </span>
          )}
          <ChevronRightIcon
            aria-hidden
            className={cn(
              "size-(--ic-row) text-faint-foreground transition-transform duration-(--t-enter) ease-standard",
              full && "-rotate-90",
            )}
          />
        </button>
      )}
    </div>
  );
}

/** `+n −m` in a row's meta: muted, as colour is kept for diff and file cards. */
function RowCounts({ additions, deletions }: { additions: number; deletions: number }) {
  return (
    <span className="inline-flex gap-1 tabular-nums">
      <span>+{additions}</span>
      <span>−{deletions}</span>
    </span>
  );
}

function editLabel({ args, status, result, isError }: ToolRendererProps): ToolLabel {
  const path = argPath(args);
  const patch = isError ? undefined : editPatch(result);
  return {
    icon: FilePenIcon,
    verb: statusVerb(status, "Editing", "Edited", "Edit failed"),
    target: path ? { kind: "path", text: path } : undefined,
    meta: patch && <RowCounts {...countPatchLines(patch)} />,
  };
}

function editCount(args: unknown): number {
  const edits = asRecord(args)?.edits;
  if (Array.isArray(edits)) return edits.length;
  return str(args, "oldText") !== undefined || str(args, "old_string") !== undefined ? 1 : 0;
}

function EditBody({ args, status, result, isError }: ToolRendererProps) {
  const path = argPath(args);
  if (result === undefined) {
    if (!isActive(status)) return null;
    const n = editCount(args);
    return <Pending label={n > 0 ? `Applying ${n} edit${n === 1 ? "" : "s"}…` : "Editing…"} />;
  }
  if (isError) return <ErrorOutput result={result} />;
  const patch = editPatch(result);
  if (!patch) return <Notice>{toolResultText(result) || "Edited"}</Notice>;
  return <ToolDiffView patch={patch} path={path ?? ""} />;
}

function editDiff({ args, status, result, isError }: ToolRendererProps): ToolDiff | undefined {
  const path = argPath(args);
  const patch = status === "done" && !isError ? editPatch(result) : undefined;
  return path && patch ? { patch, path } : undefined;
}

export const editRenderer: ToolRenderer = { label: editLabel, Body: EditBody, diff: editDiff };

function writeLabel({ args, status }: ToolRendererProps): ToolLabel {
  const path = argPath(args);
  const content = str(args, "content");
  return {
    icon: FilePlusIcon,
    verb: statusVerb(status, "Writing", "Wrote", "Write failed"),
    target: path ? { kind: "path", text: path } : undefined,
    meta: content !== undefined ? `· ${plural(lineCount(content), "line", "lines")}` : undefined,
  };
}

function WriteBody({ args, status, result, isError }: ToolRendererProps) {
  const path = argPath(args);
  const content = str(args, "content") ?? "";
  const patch = useMemo(() => allAddedPatch(path ?? "file", content), [path, content]);
  if (isError && result) return <ErrorOutput result={result} />;
  if (result === undefined && status === "streaming") return <Pending label="Writing…" />;
  if (content === "") return <Notice>Empty file</Notice>;
  return <ToolDiffView patch={patch} path={path ?? "file"} />;
}

function writeDiff({ args, status, isError }: ToolRendererProps): ToolDiff | undefined {
  const path = argPath(args);
  const content = str(args, "content");
  if (status !== "done" || isError || !path || !content) return undefined;
  return { patch: allAddedPatch(path, content), path };
}

/**
 * pi's write result carries no details, so a new file can't be told from an overwrite; the
 * content always shows as an all-added diff.
 */
export const writeRenderer: ToolRenderer = { label: writeLabel, Body: WriteBody, diff: writeDiff };

registerToolRenderer("edit", editRenderer);
registerToolRenderer("write", writeRenderer);
