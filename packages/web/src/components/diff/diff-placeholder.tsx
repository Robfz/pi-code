/**
 * Stands in for a diff until it can render highlighted: while the viewer's chunk loads, while
 * its sides are tokenised, and while a PR file's full text is read.
 */

import { Skeleton } from "@/components/ui/skeleton";
import { useUiPrefs } from "@/store/ui-prefs";
import type { ParsedPatch } from "./parse-patch";

/** Tenths of an em in the viewer's rows: the library's line height, 1.6. */
const ROW_TENTHS_EM = 16;

/** The rows a patch's view lays out unwrapped: a patch line or hunk header each. */
export function placeholderRows(parsed: ParsedPatch): number {
  return parsed.lineCount + parsed.hunkCount;
}

/**
 * A skeleton as tall as `rows` unwrapped rows at the diff font size, so the diff takes its place
 * without moving what's below. It needs no cap: past the viewer's line limit a patch waits for
 * "Show anyway", and a side past the highlighter's limit isn't tokenised, so it shows briefly.
 */
export function DiffPlaceholder({ rows }: { rows: number }) {
  const fontSize = useUiPrefs((s) => s.diffFontSize);
  return (
    <Skeleton
      role="status"
      aria-label="Loading diff"
      data-testid="diff-placeholder"
      className="rounded-none"
      style={{ fontSize, height: `${(rows * ROW_TENTHS_EM) / 10}em` }}
    />
  );
}
