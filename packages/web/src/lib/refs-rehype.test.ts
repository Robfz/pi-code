import type { Element, ElementContent, Root } from "hast";
import { describe, expect, it } from "vitest";
import { PR_LINK_CLASS, PR_LINK_TAG, REF_CLASS, rehypeRefs } from "./refs-rehype";

const text = (value: string): ElementContent => ({ type: "text", value });
const el = (tagName: string, ...children: ElementContent[]): Element => ({
  type: "element",
  tagName,
  properties: {},
  children,
});
const ref = (value: string): Element => ({
  type: "element",
  tagName: "span",
  properties: { dataCodeRef: "", role: "button", tabIndex: 0, className: REF_CLASS },
  children: [text(value)],
});

/** `node` after the plugin ran on a tree holding it. */
function run(node: Element, repo?: string): Element {
  const tree: Root = { type: "root", children: [node] };
  rehypeRefs({ ...(repo !== undefined && { repo }) })(tree);
  return tree.children[0] as Element;
}

const prRef = (value: string, number: number): Element => ({
  type: "element",
  tagName: "span",
  properties: { dataPrRef: String(number), role: "button", tabIndex: 0, className: REF_CLASS },
  children: [text(value)],
});

/** PR `number`'s GitHub link chip in `octo/repo`. */
const ghLink = (number: number): Element => ({
  type: "element",
  tagName: PR_LINK_TAG,
  properties: {
    href: `https://github.com/octo/repo/pull/${number}`,
    target: "_blank",
    rel: ["noreferrer"],
    ariaLabel: `Open #${number} on GitHub`,
    title: "Open on GitHub",
    dataPrLink: "",
    className: PR_LINK_CLASS,
  },
  children: [],
});

describe("rehypeRefs", () => {
  it("marks PR references like line references, not in links or code blocks", () => {
    expect(run(el("p", text("See #12 and @a.ts:3, "), el("code", text("#7"))))).toEqual(
      el(
        "p",
        text("See "),
        prRef("#12", 12),
        text(" and "),
        ref("@a.ts:3"),
        text(", "),
        el("code", prRef("#7", 7)),
      ),
    );
    const untouched = el("div", el("a", text("#12")), el("pre", el("code", text("#7\n"))));
    expect(run(structuredClone(untouched))).toEqual(untouched);
  });

  it("follows each PR reference with a link to it on GitHub, given the repo", () => {
    expect(
      run(el("p", text("See #12, "), el("code", text("#7")), text(" @a.ts:3")), "octo/repo"),
    ).toEqual(
      el(
        "p",
        text("See "),
        prRef("#12", 12),
        ghLink(12),
        text(", "),
        el("code", prRef("#7", 7), ghLink(7)),
        text(" "),
        ref("@a.ts:3"),
      ),
    );
    expect(run(el("p", text("See #12")))).toEqual(el("p", text("See "), prRef("#12", 12)));
  });

  it("splits references out of paragraph text", () => {
    expect(run(el("p", text("See @src/a.ts:3 and @b.ts:4-5.")))).toEqual(
      el("p", text("See "), ref("@src/a.ts:3"), text(" and "), ref("@b.ts:4-5"), text(".")),
    );
    expect(run(el("p", text("@a.ts:1")))).toEqual(el("p", ref("@a.ts:1")));
  });

  it("marks references inside inline code", () => {
    expect(run(el("p", text("In "), el("code", text("@src/a.ts:3")), text(".")))).toEqual(
      el("p", text("In "), el("code", ref("@src/a.ts:3")), text(".")),
    );
  });

  it("scans each text node on its own, so emphasis starts a reference", () => {
    expect(run(el("p", text("x"), el("em", text("@a.ts:2")), text("y")))).toEqual(
      el("p", text("x"), el("em", ref("@a.ts:2")), text("y")),
    );
    expect(run(el("li", el("strong", text("Here: @a.ts:2-3"))))).toEqual(
      el("li", el("strong", text("Here: "), ref("@a.ts:2-3"))),
    );
  });

  it("leaves links and code blocks alone", () => {
    const link = el(
      "p",
      el("a", text("@a.ts:3")),
      text(" or "),
      el("a", el("code", text("@b.ts:1"))),
    );
    expect(run(structuredClone(link))).toEqual(link);
    const block = el("pre", el("code", text("@a.ts:3\n@b.ts:4\n")));
    expect(run(structuredClone(block))).toEqual(block);
  });

  it("leaves text without references and non-references as is", () => {
    const plain = el("p", text("src/a.ts:3, @scope/pkg, a@b.c:25 and (@a.ts:3)"));
    expect(run(structuredClone(plain))).toEqual(plain);
  });

  describe("links to PRs", () => {
    const URL = "https://github.com/octo/repo/pull/12";
    const link = (href: string, ...children: ElementContent[]): Element => ({
      type: "element",
      tagName: "a",
      properties: { href },
      children,
    });
    const prChip = (number: number, ...children: ElementContent[]): Element => ({
      ...prRef("", number),
      children,
    });

    it("marks a bare link to the repo's PR as #N", () => {
      expect(run(el("p", text("See "), link(URL, text(URL))), "octo/repo")).toEqual(
        el("p", text("See "), prChip(12, text("#12")), ghLink(12)),
      );
      const files = `${URL}/files`;
      expect(run(el("p", link(files, text(files))), "octo/repo")).toEqual(
        el("p", prChip(12, text("#12")), ghLink(12)),
      );
      const [chip, gh] = run(el("p", link(`${URL}/`, text(URL))), "Octo/Repo").children;
      expect(chip).toEqual(prChip(12, text("#12")));
      expect(gh).toMatchObject({
        tagName: PR_LINK_TAG,
        properties: { href: "https://github.com/Octo/Repo/pull/12" },
      });
    });

    it("keeps a link's own text", () => {
      expect(run(el("p", link(URL, text("the "), el("em", text("fix")))), "octo/repo")).toEqual(
        el("p", prChip(12, text("the "), el("em", text("fix"))), ghLink(12)),
      );
    });

    it("leaves links to other repos, and every link without a repo", () => {
      const other = el("p", link("https://github.com/other/repo/pull/12", text("#12")));
      expect(run(structuredClone(other), "octo/repo")).toEqual(other);
      const unknown = el("p", link(URL, text(URL)));
      expect(run(structuredClone(unknown))).toEqual(unknown);
    });
  });
});
