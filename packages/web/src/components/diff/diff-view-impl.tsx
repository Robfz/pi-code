/**
 * The `@git-diff-view/react` view itself, in its own chunk: the library (with highlight.js via
 * lowlight, its own highlighter) is loaded on first use by `DiffViewer`. The view highlights with
 * Shiki (`shiki-highlighter.ts`), and a placeholder stands in for it until its highlight is ready,
 * so it renders once, highlighted.
 */

import "@git-diff-view/react/styles/diff-view-pure.css";
import "./diff-theme.css";
import {
  DiffModeEnum,
  DiffView,
  DiffViewWithMultiSelect,
  type DiffViewWithMultiSelectRef,
  type MultiSelectResult,
} from "@git-diff-view/react";
import { useEffect, useMemo, useRef, useState } from "react";
import { useUiPrefs } from "@/store/ui-prefs";
import { DiffPlaceholder } from "./diff-placeholder";
import type { LineSelection } from "./diff-viewer";
import { loadDiffHighlight } from "./shiki-highlighter";

/** Frames to wait for the view's rows before giving up on a selection or scroll target. */
const MAX_WAIT_FRAMES = 60;

/** New-side line number spans of the view's rows. */
const ROWS_SELECTOR = "[data-line-new-num]";

function newLineSelector(line: number): string {
  return `[data-line-new-num="${line}"]`;
}

/**
 * Calls `apply` with the first match of `selector` under `root`, now or on a later frame once the
 * view has rendered its rows. Returns a cancel function.
 */
function whenRendered(
  root: HTMLElement,
  selector: string,
  apply: (element: HTMLElement) => void,
): () => void {
  let frames = 0;
  let id = 0;
  const attempt = () => {
    const element = root.querySelector<HTMLElement>(selector);
    if (element) apply(element);
    else if (frames++ < MAX_WAIT_FRAMES) id = requestAnimationFrame(attempt);
  };
  attempt();
  return () => cancelAnimationFrame(id);
}

export interface DiffViewImplProps {
  oldName: string | null;
  newName: string | null;
  hunks: string[];
  /** The placeholder's height in rows (`placeholderRows`). */
  rows: number;
  dark: boolean;
  onSelectLines?: (selection: LineSelection) => void;
  selection?: LineSelection | null;
  scrollTo?: { line: number; nonce: number };
  /**
   * Each side's full text: an all-context patch needs it, and with it the library expands the
   * unchanged lines around hunks.
   */
  oldContent?: string | undefined;
  newContent?: string | undefined;
}

export default function DiffViewImpl({
  oldName,
  newName,
  hunks,
  rows,
  dark,
  onSelectLines,
  selection,
  scrollTo,
  oldContent,
  newContent,
}: DiffViewImplProps) {
  const rootRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<DiffViewWithMultiSelectRef>(null);
  const fontSize = useUiPrefs((s) => s.diffFontSize);

  // The library builds a new `DiffFile` (and clears the old one) whenever `data` is a new object.
  const data = useMemo(
    () => ({
      oldFile: { fileName: oldName, content: oldContent ?? null },
      newFile: { fileName: newName, content: newContent ?? null },
      hunks,
    }),
    [oldName, newName, hunks, oldContent, newContent],
  );

  // The view mounts once the highlight of its `data` is ready, so it never shows plain first.
  // New `data` unmounts it until that data's highlight is ready, which also gives the selectable
  // view a new selection manager for the new `DiffFile` (it keeps the one it was created with).
  const [highlight, setHighlight] = useState<{
    data: typeof data;
    props: Awaited<ReturnType<typeof loadDiffHighlight>>;
  }>();
  useEffect(() => {
    const controller = new AbortController();
    loadDiffHighlight(data, controller.signal)
      // Highlighting is cosmetic: without Shiki, the view renders plain.
      .catch(() => null)
      .then((props) => {
        if (!controller.signal.aborted) setHighlight({ data, props });
      });
    return () => controller.abort();
  }, [data]);
  const loaded = highlight?.data === data ? highlight : undefined;
  const ready = loaded !== undefined;

  // Applied in an effect: on mouseup the library marks the line just selected after calling
  // `onMultiSelectComplete`, which would overwrite a range set from inside that callback. Applied
  // again whenever the view mounts, on new data included.
  const selectionSide = selection?.side;
  const selectionStart = selection?.start;
  const selectionEnd = selection?.end;
  const clearsSelection = selection === null;
  useEffect(() => {
    const root = rootRef.current;
    if (!root || !ready || (selectionSide === undefined && !clearsSelection)) return;
    return whenRendered(root, ROWS_SELECTOR, () => {
      const view = viewRef.current;
      if (!view) return;
      view.clearSelection();
      const range =
        selectionStart === undefined || selectionEnd === undefined
          ? []
          : [selectionStart, selectionEnd];
      view.setPreselectedLines({
        old: selectionSide === "old" ? range : [],
        new: selectionSide === "new" ? range : [],
      });
    });
  }, [ready, selectionSide, selectionStart, selectionEnd, clearsSelection]);

  const scrollLine = scrollTo?.line;
  const scrollNonce = scrollTo?.nonce;
  // Scrolls whenever the view mounts, on new data included, and on a new nonce.
  // biome-ignore lint/correctness/useExhaustiveDependencies: a new nonce scrolls to the same line again
  useEffect(() => {
    const root = rootRef.current;
    if (!root || !ready || scrollLine === undefined) return;
    return whenRendered(root, newLineSelector(scrollLine), (cell) =>
      cell.scrollIntoView({ block: "center" }),
    );
  }, [ready, scrollLine, scrollNonce]);

  if (!loaded) {
    return (
      <div ref={rootRef}>
        <DiffPlaceholder rows={rows} />
      </div>
    );
  }
  const props = {
    data,
    diffViewMode: DiffModeEnum.Unified,
    diffViewTheme: dark ? ("dark" as const) : ("light" as const),
    diffViewWrap: true,
    diffViewFontSize: fontSize,
    diffViewHighlight: loaded.props !== null,
    ...loaded.props,
  };
  return (
    <div ref={rootRef}>
      {onSelectLines ? (
        <DiffViewWithMultiSelect
          ref={viewRef}
          {...props}
          onMultiSelectComplete={({ range }: MultiSelectResult) =>
            onSelectLines({
              side: range.side,
              start: range.startLineNumber,
              end: range.endLineNumber,
            })
          }
        />
      ) : (
        <DiffView {...props} />
      )}
    </div>
  );
}
