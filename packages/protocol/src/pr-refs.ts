/**
 * Pull request references in prompt and reply text: `#<number>`, a positive number without a
 * leading zero, not followed by a word character. They match anywhere in a text but within a line
 * reference (`@docs/#12-notes.md:3` names a file, not PR 12). pi-code colors them and opens the
 * PR's tab (`docs/design/10-pr-review.md`); the agent reads the text as typed. A link to one of
 * the repo's PRs on GitHub opens it too (`prNumberOfUrl`).
 */

import { type CodeRefMatch, findCodeRefs } from "./code-refs.ts";

/** A reference found in a text, at UTF-16 offsets `index` to `index + length`. */
export interface PrRefMatch {
  number: number;
  index: number;
  length: number;
}

const PR_REF = /#([1-9][0-9]*)(?!\w)/g;
/** GitHub numbers issues and PRs with 32-bit integers; a larger number can't be a PR. */
const MAX_PR_NUMBER = 2 ** 31 - 1;

/**
 * Every `#<number>` in `text`, in order. `lineRefs` are the text's line references, for a caller
 * that has them already.
 */
export function findPrRefs(text: string, lineRefs?: readonly CodeRefMatch[]): PrRefMatch[] {
  const matches = [...text.matchAll(PR_REF)];
  if (matches.length === 0) return [];
  const lines = lineRefs ?? findCodeRefs(text);
  // Both lists are in text order: one walk over the line references.
  let next = 0;
  return matches.flatMap((match) => {
    const ref = { number: Number(match[1]), index: match.index, length: match[0].length };
    let line = lines[next];
    while (line !== undefined && line.index + line.length <= ref.index) line = lines[++next];
    const inLineRef = line !== undefined && line.index < ref.index + ref.length;
    return ref.number > MAX_PR_NUMBER || inLineRef ? [] : [ref];
  });
}

/** The distinct PRs `text` names, in order. */
export function prRefNumbers(text: string): number[] {
  return [...new Set(findPrRefs(text).map((ref) => ref.number))];
}

const PR_URL = /^https:\/\/github\.com\/([\w.-]+\/[\w.-]+)\/pull\/([1-9][0-9]*)(?:[/?#].*)?$/i;

/**
 * The number of the PR `url` links to on GitHub (`https://github.com/<repo>/pull/<number>`, then
 * maybe a `/`, `?` or `#` part), when it is one of `repo`'s (`owner/name`, in any case).
 */
export function prNumberOfUrl(url: string, repo: string): number | undefined {
  const [, owner, digits] = PR_URL.exec(url) ?? [];
  if (owner?.toLowerCase() !== repo.toLowerCase()) return undefined;
  const number = Number(digits);
  return number > MAX_PR_NUMBER ? undefined : number;
}
