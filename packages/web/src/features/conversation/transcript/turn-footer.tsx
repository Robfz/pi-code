import { ChevronRightIcon, GitCompareIcon } from "lucide-react";
import { Fragment, type ReactNode } from "react";
import { PHONE_HIT_AREA, ROW_INTERACTION } from "@/components/collapsible-row";
import { CopyButton } from "@/components/copy-button";
import { useOpenChanges } from "@/features/review/open-reference";
import { splitPath } from "@/lib/paths";
import { formatCost, formatSeconds } from "@/lib/time";
import { cn } from "@/lib/utils";
import type { TurnFile, TurnStats } from "@/store/turns";
import { useUiPrefs } from "@/store/ui-prefs";
import { plural } from "@/tools/common";
import { DiffCounts } from "@/tools/file-edits";

/** Files listed in the card; the rest are counted in a last row. */
export const FILE_ROWS = 5;

const ROW = cn(
  "flex min-h-(--row-1) w-full min-w-0 items-center gap-3 rounded-8 px-2 text-left",
  ROW_INTERACTION,
);

function FileRow({ file, dir, onOpen }: { file: TurnFile; dir?: string; onOpen(): void }) {
  const { base } = splitPath(file.path);
  return (
    <button type="button" data-testid="turn-file" onClick={onOpen} className={ROW}>
      <span
        title={file.written ? "Written" : "Modified"}
        className="flex w-(--ic-row) shrink-0 justify-center font-mono text-micro font-semibold text-muted-foreground"
      >
        {file.written ? "W" : "M"}
      </span>
      <span className="flex min-w-0 flex-1 items-baseline gap-2 overflow-hidden whitespace-nowrap">
        <span className="min-w-0 shrink-0 truncate font-mono text-mono text-foreground">
          {base}
        </span>
        {dir && <span className="min-w-0 truncate text-micro text-faint-foreground">{dir}</span>}
      </span>
      <DiffCounts additions={file.additions} deletions={file.deletions} />
    </button>
  );
}

/**
 * The files a finished turn changed (`docs/design/09-ui-overhaul.md`, "Changed files"): a card
 * headed "Changed files +n −m", with the folder they share when they all share one, then a row
 * per file (M modified, W written; the first `FILE_ROWS`, then a count of the rest) and "Review
 * changes", which open the Changes tab (the pane on desktop, the page on phones).
 */
export function FilesCard({ files }: { files: NonNullable<TurnStats["files"]> }) {
  const openChanges = useOpenChanges();
  const shown = files.list.map((file) => ({ file, dir: splitPath(file.path).dir }));
  const shared = shown.every(({ dir }) => dir === shown[0]?.dir) ? shown[0]?.dir : undefined;
  return (
    <div data-testid="turn-files" className="flex min-w-0 flex-col rounded-16 bg-fill p-2">
      <div className="flex min-h-(--row-1) min-w-0 items-center gap-3 px-2 text-sm font-semibold">
        <GitCompareIcon aria-hidden className="size-(--ic-row) shrink-0 text-muted-foreground" />
        <span className="flex min-w-0 flex-1 items-baseline gap-2 overflow-hidden whitespace-nowrap">
          <span className="shrink-0">Changed files</span>
          {shared && (
            <span className="min-w-0 truncate text-micro font-normal text-faint-foreground">
              {shared}
            </span>
          )}
        </span>
        <DiffCounts additions={files.additions} deletions={files.deletions} />
      </div>
      {shown.slice(0, FILE_ROWS).map(({ file, dir }) => (
        <FileRow
          key={file.path}
          file={file}
          dir={shared === undefined ? dir : undefined}
          onOpen={openChanges}
        />
      ))}
      {shown.length > FILE_ROWS && (
        <button
          type="button"
          onClick={openChanges}
          className={cn(ROW, "text-sm text-muted-foreground")}
        >
          <span className="w-(--ic-row) shrink-0" />
          {plural(shown.length - FILE_ROWS, "more file", "more files")}
        </button>
      )}
      <button
        type="button"
        onClick={openChanges}
        className="mt-2 flex min-h-(--row-1) items-center justify-center gap-2 rounded-8 bg-accent text-sm font-medium text-brand-text outline-none transition-colors duration-(--t-fast) focus-visible:ring-2 focus-visible:ring-ring/50 active:bg-chip [@media(hover:hover)]:hover:bg-chip"
      >
        Review changes
        <ChevronRightIcon aria-hidden className="size-(--ic-row)" />
      </button>
    </div>
  );
}

/**
 * The line under a finished turn (`docs/design/09-ui-overhaul.md`, "Turn footer"): duration (not
 * in Compact, whose "Worked" row has it), cost, then Copy for the final text.
 */
export function TurnFooter({ stats }: { stats: TurnStats }) {
  const compact = useUiPrefs((s) => s.density === "compact");
  const parts: { key: string; node: ReactNode }[] = [];
  if (!compact && stats.durationMs !== undefined) {
    parts.push({ key: "duration", node: <span>{formatSeconds(stats.durationMs)}</span> });
  }
  parts.push({ key: "cost", node: <span>{formatCost(stats.cost)}</span> });

  return (
    <div
      data-testid="turn-footer"
      className="flex min-h-8 min-w-0 items-center gap-2 text-meta text-faint-foreground tabular-nums"
    >
      {parts.map((part, index) => (
        <Fragment key={part.key}>
          {index > 0 && <span aria-hidden>·</span>}
          {part.node}
        </Fragment>
      ))}
      {stats.finalText !== undefined && (
        <CopyButton
          text={stats.finalText}
          label="Copy response"
          className={`${PHONE_HIT_AREA} h-8 rounded-full px-2 text-meta text-muted-foreground [&_svg]:size-(--ic-meta)!`}
        >
          Copy
        </CopyButton>
      )}
    </div>
  );
}
