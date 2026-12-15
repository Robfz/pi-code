/**
 * Rehype plugin that marks line references (`@path:N`, `docs/design/07-code-review.md`,
 * "Clickable references") in rendered Markdown as `span[data-code-ref]` buttons, and PR
 * references (`#<number>`, `docs/design/10-pr-review.md`) as `span[data-pr-ref]` ones styled
 * alike. Text inside `pre` and `a` is left alone. Each text node is scanned on its own, so a node
 * start (inline code, emphasis) counts as a reference start.
 */

import type { Element, ElementContent, Root, RootContent, Text } from "hast";
import { REF_COLOR, splitRefs } from "./refs";

const SKIPPED = new Set(["pre", "a"]);

/** A mono chip, as in assistant text (`index.css` drops the chip inside inline code). */
export const REF_CLASS = [
  "cursor-pointer",
  "hover:underline",
  REF_COLOR,
  "bg-link/12",
  "rounded-[5px]",
  "px-[0.38em]",
  "py-[0.12em]",
  "font-mono",
  "text-[0.875em]",
];

/** `node` split into text and reference spans, or `null` without references. */
function split(node: Text): ElementContent[] | null {
  const parts = splitRefs(node.value);
  if (parts.every((part) => part.kind === "text")) return null;
  return parts.map((part) =>
    part.kind === "text"
      ? { type: "text", value: part.text }
      : {
          type: "element",
          tagName: "span",
          properties: {
            ...(part.kind === "line" ? { dataCodeRef: "" } : { dataPrRef: String(part.pr) }),
            role: "button",
            tabIndex: 0,
            className: REF_CLASS,
          },
          children: [{ type: "text", value: part.text }],
        },
  );
}

function visit(parent: Root | Element) {
  const children: RootContent[] = [];
  for (const child of parent.children) {
    if (child.type === "text") {
      children.push(...(split(child) ?? [child]));
      continue;
    }
    if (child.type === "element" && !SKIPPED.has(child.tagName)) visit(child);
    children.push(child);
  }
  // A text node's replacements are element content, so the children keep the parent's kind.
  parent.children = children as ElementContent[];
}

export function rehypeRefs() {
  return (tree: Root) => {
    visit(tree);
  };
}
