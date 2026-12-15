/**
 * Line references (`docs/design/07-code-review.md`) and PR references (`#<number>`,
 * `docs/design/10-pr-review.md`) in text, for the views that show them.
 */

import { type CodeRefMatch, findCodeRefs, findPrRefs } from "@pi-code/protocol";

/** The color of a reference wherever it shows. */
export const REF_COLOR = "text-link";

/** A run of text: plain, a line reference with its `match`, or a PR reference with its number. */
export type RefPart =
  | { kind: "text"; text: string }
  | { kind: "line"; text: string; match: CodeRefMatch }
  | { kind: "pr"; text: string; pr: number };

/** `text` as plain and reference runs, in order; no run is empty. */
export function splitRefs(text: string): RefPart[] {
  const lineRefs = findCodeRefs(text);
  const refs = [
    ...lineRefs.map((match) => ({ ...match, part: { kind: "line", match } as const })),
    ...findPrRefs(text, lineRefs).map((pr) => ({
      ...pr,
      part: { kind: "pr", pr: pr.number } as const,
    })),
  ].sort((a, b) => a.index - b.index);
  const parts: RefPart[] = [];
  let last = 0;
  for (const { index, length, part } of refs) {
    const end = index + length;
    if (index > last) parts.push({ kind: "text", text: text.slice(last, index) });
    parts.push({ ...part, text: text.slice(index, end) });
    last = end;
  }
  if (last < text.length) parts.push({ kind: "text", text: text.slice(last) });
  return parts;
}
