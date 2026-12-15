/**
 * Rehype plugin that marks line references (`@path:N`, `docs/design/07-code-review.md`,
 * "Clickable references") in rendered Markdown as `span[data-code-ref]` buttons, and PR
 * references (`#<number>`, `docs/design/10-pr-review.md`) as `span[data-pr-ref]` ones styled
 * alike. Text inside `pre` and `a` is left alone. Each text node is scanned on its own, so a node
 * start (inline code, emphasis) counts as a reference start. With the conversation's `repo`, a
 * link to one of its PRs on GitHub becomes a PR reference too, reading `#N` when it showed its
 * URL.
 */

import { prNumberOfUrl } from "@pi-code/protocol";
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

/** A reference span: `properties` mark its kind. */
function refSpan(properties: Element["properties"], children: ElementContent[]): Element {
  return {
    type: "element",
    tagName: "span",
    properties: { ...properties, role: "button", tabIndex: 0, className: REF_CLASS },
    children,
  };
}

/** `node` split into text and reference spans, or `null` without references. */
function split(node: Text): ElementContent[] | null {
  const parts = splitRefs(node.value);
  if (parts.every((part) => part.kind === "text")) return null;
  return parts.map((part) => {
    if (part.kind === "text") return { type: "text", value: part.text };
    return refSpan(part.kind === "line" ? { dataCodeRef: "" } : { dataPrRef: String(part.pr) }, [
      { type: "text", value: part.text },
    ]);
  });
}

function textOf(node: ElementContent): string {
  if (node.type === "text") return node.value;
  return node.type === "element" ? node.children.map(textOf).join("") : "";
}

const withoutTrailingSlash = (url: string) => url.replace(/\/$/, "");

/**
 * Link `node` as a PR reference when it links to one of `repo`'s PRs: `#N` when its text is the
 * URL (an autolink), else its own content. `null` for any other link.
 */
function prLink(node: Element, repo: string): Element | null {
  const { href } = node.properties;
  if (typeof href !== "string") return null;
  const number = prNumberOfUrl(href, repo);
  if (number === undefined) return null;
  const bare = withoutTrailingSlash(textOf(node)) === withoutTrailingSlash(href);
  return refSpan(
    { dataPrRef: String(number) },
    bare ? [{ type: "text", value: `#${number}` }] : node.children,
  );
}

function visit(parent: Root | Element, repo: string | undefined) {
  const children: RootContent[] = [];
  for (const child of parent.children) {
    if (child.type === "text") {
      children.push(...(split(child) ?? [child]));
      continue;
    }
    if (child.type === "element" && child.tagName === "a" && repo !== undefined) {
      children.push(prLink(child, repo) ?? child);
      continue;
    }
    if (child.type === "element" && !SKIPPED.has(child.tagName)) visit(child, repo);
    children.push(child);
  }
  // A text node's replacements are element content, so the children keep the parent's kind.
  parent.children = children as ElementContent[];
}

/** `repo`: the conversation's GitHub repo (`owner/name`), whose PR links become references. */
export function rehypeRefs({ repo }: { repo?: string } = {}) {
  return (tree: Root) => {
    visit(tree, repo);
  };
}
