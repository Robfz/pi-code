/**
 * The `@git-diff-view/react` view itself, in its own chunk: the library (with highlight.js via
 * lowlight, its own highlighter) is loaded on first use by `DiffViewer`. The view highlights with
 * Shiki (`shiki-highlighter.ts`).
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

// A new key per parsed patch remounts the selectable view, so its selection manager follows
// the patch's `DiffFile` (it keeps the one it was created with).
let nextViewKey = 0;

export interface DiffViewImplProps {
  oldName: string | null;
  newName: string | null;
  hunks: string[];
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
  const view = useMemo(
    () => ({
      key: nextViewKey++,
      data: {
        oldFile: { fileName: oldName, content: oldContent ?? null },
        newFile: { fileName: newName, content: newContent ?? null },
        hunks,
      },
    }),
    [oldName, newName, hunks, oldContent, newContent],
  );

  // The view renders plain until its highlighter is ready, then highlights once with it.
  const [highlight, setHighlight] = useState<{
    data: typeof view.data;
    props: Awaited<ReturnType<typeof loadDiffHighlight>>;
  }>();
  useEffect(() => {
    const controller = new AbortController();
    loadDiffHighlight(view.data, controller.signal)
      // Highlighting is cosmetic: without Shiki, the view stays plain.
      .catch(() => null)
      .then((props) => {
        if (!controller.signal.aborted) setHighlight({ data: view.data, props });
      });
    return () => controller.abort();
  }, [view.data]);
  const highlightProps = highlight?.data === view.data ? highlight.props : null;

  // Applied in an effect: on mouseup the library marks the line just selected after calling
  // `onMultiSelectComplete`, which would overwrite a range set from inside that callback.
  const selectionSide = selection?.side;
  const selectionStart = selection?.start;
  const selectionEnd = selection?.end;
  const clearsSelection = selection === null;
  // biome-ignore lint/correctness/useExhaustiveDependencies: re-applied when the view remounts on a new patch
  useEffect(() => {
    const root = rootRef.current;
    if (!root || (selectionSide === undefined && !clearsSelection)) return;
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
  }, [view, selectionSide, selectionStart, selectionEnd, clearsSelection]);

  const scrollLine = scrollTo?.line;
  const scrollNonce = scrollTo?.nonce;
  // biome-ignore lint/correctness/useExhaustiveDependencies: a new nonce scrolls to the same line again
  useEffect(() => {
    const root = rootRef.current;
    if (!root || scrollLine === undefined) return;
    return whenRendered(root, newLineSelector(scrollLine), (cell) =>
      cell.scrollIntoView({ block: "center" }),
    );
  }, [scrollLine, scrollNonce]);

  const props = {
    data: view.data,
    diffViewMode: DiffModeEnum.Unified,
    diffViewTheme: dark ? ("dark" as const) : ("light" as const),
    diffViewWrap: true,
    diffViewFontSize: fontSize,
    diffViewHighlight: highlightProps !== null,
    ...highlightProps,
  };
  return (
    <div ref={rootRef}>
      {onSelectLines ? (
        <DiffViewWithMultiSelect
          key={view.key}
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
