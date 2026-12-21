/**
 * Rehype plugin that marks line references (`@path:N`, `docs/design/07-code-review.md`,
 * "Clickable references") in rendered Markdown as `span[data-code-ref]` buttons, and PR
 * references (`#<number>`, `docs/design/10-pr-review.md`) as `span[data-pr-ref]` ones styled
 * alike. Text inside `pre` and `a` is left alone. Each text node is scanned on its own, so a node
 * start (inline code, emphasis) counts as a reference start. With the conversation's `repo`, a
 * link to one of its PRs on GitHub becomes a PR reference too, reading `#N` when it showed its
 * URL, and every PR reference is followed by a `PR_LINK_TAG` element: an icon chip linking to the
 * PR on GitHub (`Markdown` renders it as an `a`, apart from Streamdown's links).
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

/**
 * The tag of a PR's GitHub link chip. Not `a`: Streamdown's links open behind a confirmation
 * dialog, and this one is a plain new-tab link.
 */
export const PR_LINK_TAG = "pr-link";

/** An icon chip beside a PR reference (`index.css` drops the chip inside inline code too). */
export const PR_LINK_CLASS = [
  "ml-[0.2em]",
  REF_COLOR,
  "bg-link/12",
  "hover:bg-link/20",
  "rounded-[5px]",
  "px-[0.3em]",
  "py-[0.12em]",
  "font-mono",
  "text-[0.875em]",
];

/** PR `number`'s reference span, followed by its GitHub link chip with a `repo`. */
function prRef(number: number, children: ElementContent[], repo: string | undefined) {
  const span = refSpan({ dataPrRef: String(number) }, children);
  if (repo === undefined) return [span];
  const link: Element = {
    type: "element",
    tagName: PR_LINK_TAG,
    properties: {
      href: `https://github.com/${repo}/pull/${number}`,
      target: "_blank",
      rel: ["noreferrer"],
      ariaLabel: `Open #${number} on GitHub`,
      title: "Open on GitHub",
      dataPrLink: "",
      className: PR_LINK_CLASS,
    },
    children: [],
  };
  return [span, link];
}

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
function split(node: Text, repo: string | undefined): ElementContent[] | null {
  const parts = splitRefs(node.value);
  if (parts.every((part) => part.kind === "text")) return null;
  return parts.flatMap((part): ElementContent[] => {
    const children: ElementContent[] = [{ type: "text", value: part.text }];
    if (part.kind === "text") return children;
    if (part.kind === "pr") return prRef(part.pr, children, repo);
    return [refSpan({ dataCodeRef: "" }, children)];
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
function prLink(node: Element, repo: string): Element[] | null {
  const { href } = node.properties;
  if (typeof href !== "string") return null;
  const number = prNumberOfUrl(href, repo);
  if (number === undefined) return null;
  const bare = withoutTrailingSlash(textOf(node)) === withoutTrailingSlash(href);
  return prRef(number, bare ? [{ type: "text", value: `#${number}` }] : node.children, repo);
}

function visit(parent: Root | Element, repo: string | undefined) {
  const children: RootContent[] = [];
  for (const child of parent.children) {
    if (child.type === "text") {
      children.push(...(split(child, repo) ?? [child]));
      continue;
    }
    if (child.type === "element" && child.tagName === "a" && repo !== undefined) {
      children.push(...(prLink(child, repo) ?? [child]));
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
