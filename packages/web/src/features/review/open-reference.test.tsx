import type { SessionEntry } from "@pi-code/protocol";
import { createMemoryHistory } from "@tanstack/react-router";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { toast } from "sonner";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "@/App";
import { stubCanvas } from "@/components/diff/testing";
import { createQueryClient } from "@/lib/query-client";
import { DESKTOP_QUERY } from "@/lib/use-media-query";
import { createAppRouter } from "@/router";
import { stubMatchMedia } from "@/test/dom-stubs";
import { sendBaseline, sendFrame } from "@/test/fake-event-source";
import { makeAgent, makePr, makeSnapshot } from "@/test/fixtures";
import { stubFetch } from "@/test/render";
import { useReviewStore } from "./review-state";

vi.mock("sonner", async (importOriginal) => {
  const actual = await importOriginal<typeof import("sonner")>();
  return { ...actual, toast: Object.assign(vi.fn(), { error: vi.fn() }) };
});

beforeAll(stubCanvas);
beforeEach(() => {
  Element.prototype.scrollIntoView = () => {};
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.mocked(toast).mockClear();
  vi.mocked(toast.error).mockClear();
  delete (Element.prototype as Partial<Element>).scrollIntoView;
});

const message = (id: string, parentId: string | null, body: Record<string, unknown>) =>
  ({
    id,
    parentId,
    timestamp: new Date(0).toISOString(),
    type: "message",
    message: { timestamp: 0, ...body },
  }) as unknown as SessionEntry;

const TRANSCRIPT = {
  entries: [
    message("u1", null, { role: "user", content: "Look at @src/a.ts:3-4 and `@b.ts:2`" }),
    message("a1", "u1", {
      role: "assistant",
      stopReason: "stop",
      content: [
        {
          type: "text",
          text: "See @src/a.ts:2, `@3f2a9c1:./src/a.ts:4` and src/a.ts:3.\n\n```\n@src/a.ts:1\n```",
        },
      ],
    }),
  ],
  leafId: "a1",
};

/** The `rev` of each file read, `null` for a working-tree copy. */
let readRevs: (string | null)[] = [];

/** The app at `/agents/a1` with a transcript holding references; every file has 6 lines. */
async function renderApp({ desktop }: { desktop: boolean }) {
  stubMatchMedia((query) => desktop && query === DESKTOP_QUERY);
  readRevs = [];
  stubFetch((call) => {
    if (call.url === "/api/agents/a1/snapshot")
      return [200, makeSnapshot({ agent: makeAgent({ id: "a1" }), transcript: TRANSCRIPT })];
    if (call.url === "/api/agents/a1/git/diff") return [200, { oldRev: "abc", files: [] }];
    if (call.url === "/api/agents/a1/files/content") {
      const params = new URLSearchParams(call.search);
      const path = params.get("path") ?? "";
      const rev = params.get("rev");
      readRevs.push(rev);
      return [
        200,
        {
          path,
          ...(rev !== null && { rev }),
          content: "1\n2\n3\n4\n5\n6\n",
          binary: false,
          tooLarge: false,
        },
      ];
    }
    return undefined;
  });
  const router = createAppRouter({
    history: createMemoryHistory({ initialEntries: ["/agents/a1"] }),
  });
  render(<App router={router} queryClient={createQueryClient()} />);
  sendBaseline([makeAgent({ id: "a1" })]);
  return { router };
}

const references = (root: HTMLElement) =>
  Array.from(root.querySelectorAll<HTMLElement>("[data-code-ref]"));

/** New-side numbers of the marked rows. */
function marked(): string[] {
  return Array.from(document.querySelectorAll(".diff-line-num.diff-multi-select-active")).map(
    (cell) => cell.querySelector("[data-line-new-num]")?.getAttribute("data-line-new-num") ?? "",
  );
}

/** The Files tab is selected and shows `path` with `lines` marked. */
async function expectFileOpen(root: HTMLElement, path: string, lines: string[]) {
  expect(await within(root).findByRole("tab", { name: "Files" })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  expect(await within(root).findByRole("heading", { name: path })).toBeInTheDocument();
  await waitFor(() => expect(marked()).toEqual(lines), { timeout: 5000 });
}

describe("references in messages", () => {
  it("colors references in user messages, inline code included", async () => {
    await renderApp({ desktop: true });
    const user = await screen.findByTestId("user-message");
    const buttons = within(user).getAllByRole("button");
    expect(buttons.map((button) => button.textContent)).toEqual(["@src/a.ts:3-4", "@b.ts:2"]);
    for (const button of buttons) expect(button).toHaveClass("text-link");
  });

  it("colors references in assistant text, not bare paths or code blocks", async () => {
    await renderApp({ desktop: true });
    const assistant = await screen.findByTestId("assistant-text");
    await waitFor(() =>
      expect(references(assistant).map((ref) => ref.textContent)).toEqual([
        "@src/a.ts:2",
        "@3f2a9c1:./src/a.ts:4",
      ]),
    );
    const [plain, inCode] = references(assistant);
    expect(plain).toHaveAttribute("role", "button");
    expect(plain).toHaveAttribute("tabindex", "0");
    expect(plain).toHaveClass("text-link");
    expect(inCode?.parentElement?.tagName).toBe("CODE");
    expect(assistant).toHaveTextContent("and src/a.ts:3.");
  });

  it("a click opens the pane's Files tab at those lines on desktop", async () => {
    const { router } = await renderApp({ desktop: true });
    const user = await screen.findByTestId("user-message");
    await userEvent.setup().click(within(user).getByRole("button", { name: "@src/a.ts:3-4" }));
    const pane = await screen.findByRole("complementary", { name: "Review" });
    await expectFileOpen(pane, "src/a.ts", ["3", "4"]);
    expect(router.state.location.pathname).toBe("/agents/a1");
    expect(toast).not.toHaveBeenCalled();
  });

  it("Enter on a reference in a reply opens it; a version-named one at its version", async () => {
    await renderApp({ desktop: true });
    const assistant = await screen.findByTestId("assistant-text");
    const versioned = await waitFor(() => {
      const ref = references(assistant)[1];
      if (!ref) throw new Error("no reference");
      return ref;
    });
    versioned.focus();
    fireEvent.keyDown(versioned, { key: "Enter" });
    const pane = await screen.findByRole("complementary", { name: "Review" });
    await expectFileOpen(pane, "src/a.ts", ["4"]);
    expect(within(pane).getByTitle("As committed in 3f2a9c1")).toHaveTextContent("@3f2a9c1");
    expect(readRevs).toEqual(["3f2a9c1"]);
    expect(toast).not.toHaveBeenCalled();
    expect(useReviewStore.getState().reviews.a1?.paneOpen).toBe(true);
  });

  it("a click navigates to the review page at those lines on phones", async () => {
    const { router } = await renderApp({ desktop: false });
    const assistant = await screen.findByTestId("assistant-text");
    const ref = await within(assistant).findByText("@src/a.ts:2");
    await userEvent.setup().click(ref);
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/a1/diff"));
    expect(screen.queryByRole("complementary", { name: "Review" })).toBeNull();
    await expectFileOpen(document.body, "src/a.ts", ["2"]);
  });
});

describe("PR references in messages", () => {
  const transcript = (reply: string) => ({
    entries: [
      message("u1", null, { role: "user", content: "Look at #12" }),
      message("a1", "u1", {
        role: "assistant",
        stopReason: "stop",
        content: [{ type: "text", text: reply }],
      }),
    ],
    leafId: "a1",
  });
  const SESSION = "/s/a1.jsonl";

  /**
   * The app at `/agents/a1` (folder on GitHub as `o/r`) with PR 7 open and `reply` as the
   * assistant's text; opening 12 succeeds, any other number isn't a PR. Opening PR `held`
   * answers only once `release` is called.
   */
  async function renderPrApp({
    desktop,
    held,
    reply = "#12 builds on `#7`; #99 is an issue.",
  }: {
    desktop: boolean;
    held?: number;
    reply?: string;
  }) {
    stubMatchMedia((query) => desktop && query === DESKTOP_QUERY);
    const agent = makeAgent({ id: "a1", sessionFile: SESSION });
    let release = () => {};
    const released = new Promise<void>((resolve) => {
      release = resolve;
    });
    const { calls } = stubFetch(async (call) => {
      if (call.url === "/api/agents/a1/snapshot") {
        const gitStatus = { branch: "main", dirty: false, repo: "o/r" };
        return [200, makeSnapshot({ agent, transcript: transcript(reply), gitStatus })];
      }
      if (call.url === "/api/agents/a1/prs") {
        const { number } = call.body as { number: number };
        if (number === held) await released;
        return number === 12
          ? [200, { pr: makePr() }]
          : [404, { error: { code: "pr_not_found", message: "no such pull request" } }];
      }
      if (call.url === "/api/agents/a1/git/diff") return [200, { files: [] }];
      return undefined;
    });
    const router = createAppRouter({
      history: createMemoryHistory({ initialEntries: ["/agents/a1"] }),
    });
    render(<App router={router} queryClient={createQueryClient()} />);
    sendFrame({
      type: "baseline",
      agents: [agent],
      sessions: [],
      branches: {},
      sidebar: { pinned: [], collapsed: [], mains: {} },
      prs: { [SESSION]: [makePr({ number: 7, title: "Seven" })] },
    });
    const opens = () => calls.filter((call) => call.url === "/api/agents/a1/prs");
    const rpcs = () => calls.filter((call) => call.url === "/api/agents/a1/rpc");
    return { router, opens, rpcs, release };
  }

  const prRefs = (root: HTMLElement) =>
    Array.from(root.querySelectorAll<HTMLElement>("[data-pr-ref]"));

  it("links them in user messages and assistant text, inline code included", async () => {
    await renderPrApp({ desktop: true });
    const user = await screen.findByTestId("user-message");
    expect(within(user).getByRole("button", { name: "#12" })).toHaveClass("text-link");
    const assistant = await screen.findByTestId("assistant-text");
    await waitFor(() =>
      expect(prRefs(assistant).map((ref) => ref.textContent)).toEqual(["#12", "#7", "#99"]),
    );
    expect(prRefs(assistant)[1]?.parentElement?.tagName).toBe("CODE");
  });

  it("a click opens the pane on a new PR's tab at once, loading until it opens", async () => {
    const { router, opens, rpcs, release } = await renderPrApp({ desktop: true, held: 12 });
    const user = await screen.findByTestId("user-message");
    await userEvent.setup().click(within(user).getByRole("button", { name: "#12" }));
    const pane = await screen.findByRole("complementary", { name: "Review" });
    const tab = within(pane).getByRole("tab", { name: "#12" });
    expect(tab).toHaveAttribute("aria-selected", "true");
    expect(tab.querySelector(".animate-spin")).not.toBeNull();
    expect(within(pane).getByTestId("pr-opening")).toContainElement(
      within(pane).getByTestId("diff-loading"),
    );
    await waitFor(() => expect(opens().map((call) => call.body)).toEqual([{ number: 12 }]));
    // Shown from the route's answer, before any `prs` frame.
    release();
    expect(await within(pane).findByTestId("pr-header")).toHaveTextContent("Speed up the parser");
    expect(within(pane).queryByTestId("pr-opening")).toBeNull();
    expect(within(pane).getByRole("tab", { name: "#12" })).toHaveAttribute("aria-selected", "true");
    expect(
      within(pane).getByRole("tab", { name: "#12" }).querySelector(".animate-spin"),
    ).toBeNull();
    expect(router.state.location.pathname).toBe("/agents/a1");
    expect(toast.error).not.toHaveBeenCalled();
    expect(rpcs()).toEqual([]);
  });

  it("an open PR's tab opens without a request; Enter works in assistant text", async () => {
    const { opens } = await renderPrApp({ desktop: true });
    const assistant = await screen.findByTestId("assistant-text");
    const seven = await waitFor(() => {
      const ref = prRefs(assistant)[1];
      if (!ref) throw new Error("no reference");
      return ref;
    });
    seven.focus();
    fireEvent.keyDown(seven, { key: "Enter" });
    const pane = await screen.findByRole("complementary", { name: "Review" });
    expect(await within(pane).findByRole("tab", { name: "#7" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(opens()).toEqual([]);
  });

  it("a number that isn't a PR is a toast, and its tab goes", async () => {
    const { release } = await renderPrApp({ desktop: true, held: 99 });
    const assistant = await screen.findByTestId("assistant-text");
    const issue = await waitFor(() => {
      const ref = prRefs(assistant)[2];
      if (!ref) throw new Error("no reference");
      return ref;
    });
    await userEvent.setup().click(issue);
    const pane = await screen.findByRole("complementary", { name: "Review" });
    expect(within(pane).getByRole("tab", { name: "#99" })).toHaveAttribute("aria-selected", "true");
    release();
    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith("Couldn't open #99: no such pull request"),
    );
    expect(within(pane).queryByRole("tab", { name: "#99" })).toBeNull();
    expect(within(pane).getByRole("tab", { name: "Changes" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
  });

  it("a click navigates to the review page on its tab on phones, loading until it opens", async () => {
    const { router, release } = await renderPrApp({ desktop: false, held: 12 });
    const user = await screen.findByTestId("user-message");
    await userEvent.setup().click(within(user).getByRole("button", { name: "#12" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/a1/diff"));
    expect(useReviewStore.getState().reviews.a1?.tab).toBe("pr:12");
    expect(await screen.findByTestId("pr-opening")).toBeInTheDocument();
    release();
    expect(await screen.findByTestId("pr-header")).toHaveTextContent("Speed up the parser");
  });

  it("links to the repo's PRs in a reply are PR references; a click opens one", async () => {
    const { opens } = await renderPrApp({
      desktop: true,
      reply:
        "See https://github.com/o/r/pull/12/files, [the seven](https://github.com/o/r/pull/7) " +
        "and https://github.com/x/y/pull/5.",
    });
    const assistant = await screen.findByTestId("assistant-text");
    await waitFor(() =>
      expect(prRefs(assistant).map((ref) => ref.textContent)).toEqual(["#12", "the seven"]),
    );
    // Another repo's PR stays a link.
    expect(within(assistant).getByText("https://github.com/x/y/pull/5")).toHaveAttribute(
      "data-streamdown",
      "link",
    );
    await userEvent.setup().click(within(assistant).getByText("#12"));
    const pane = await screen.findByRole("complementary", { name: "Review" });
    expect(await within(pane).findByTestId("pr-header")).toHaveTextContent("Speed up the parser");
    expect(opens().map((call) => call.body)).toEqual([{ number: 12 }]);
  });

  it("a PR reference's GitHub link opens GitHub, not the pane", async () => {
    const { opens, rpcs } = await renderPrApp({
      desktop: true,
      reply: "#12 and https://github.com/o/r/pull/7/files",
    });
    const assistant = await screen.findByTestId("assistant-text");
    const twelve = await within(assistant).findByRole("link", { name: "Open #12 on GitHub" });
    expect(twelve).toHaveAttribute("href", "https://github.com/o/r/pull/12");
    expect(twelve).toHaveAttribute("target", "_blank");
    expect(within(assistant).getByRole("link", { name: "Open #7 on GitHub" })).toHaveAttribute(
      "href",
      "https://github.com/o/r/pull/7",
    );
    // Not prevented, so the browser follows it.
    expect(fireEvent.click(twelve)).toBe(true);
    twelve.focus();
    expect(fireEvent.keyDown(twelve, { key: "Enter" })).toBe(true);
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(screen.queryByRole("complementary", { name: "Review" })).toBeNull();
    expect(opens()).toEqual([]);
    expect(rpcs()).toEqual([]);
  });
});
