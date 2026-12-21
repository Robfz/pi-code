import type { SessionEntry, Snapshot } from "@pi-code/protocol";
import { createMemoryHistory } from "@tanstack/react-router";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { App } from "@/App";
import { stubCanvas } from "@/components/diff/testing";
import { createQueryClient } from "@/lib/query-client";
import { DESKTOP_QUERY } from "@/lib/use-media-query";
import { createAppRouter } from "@/router";
import { useDrafts } from "@/store/drafts";
import { stubMatchMedia } from "@/test/dom-stubs";
import { sendBaseline, sendFrame } from "@/test/fake-event-source";
import { makeAgent, makePr, makeSnapshot } from "@/test/fixtures";
import { stubFetch } from "@/test/render";
import { fixtureEditPatch } from "@/tools/testing";
import { useReviewStore } from "./review-state";

beforeAll(stubCanvas);
afterEach(() => vi.unstubAllGlobals());

const gitPatch = () =>
  `diff --git a/notes.txt b/notes.txt\nindex 1..2 100644\n${fixtureEditPatch()}`;

const SESSION_FILE = "/sessions/a1.jsonl";

/** A reload of the review state: the in-memory state is gone and the persisted one read back. */
async function reloadReviewState() {
  const saved = localStorage.getItem("pi-code:review") ?? "";
  useReviewStore.setState({ reviews: {} });
  localStorage.setItem("pi-code:review", saved);
  await act(() => useReviewStore.persist.rehydrate());
}

/**
 * The app at `path` with agent a1 open; one changed file, an empty file search; `attached`, its
 * conversation has PR 12 open.
 */
async function renderApp(
  path: string,
  {
    desktop,
    snapshot,
    attached = false,
  }: { desktop: boolean; snapshot?: Partial<Snapshot>; attached?: boolean },
) {
  stubMatchMedia((query) => desktop && query === DESKTOP_QUERY);
  const agent = makeAgent({ id: "a1", ...(attached && { sessionFile: SESSION_FILE }) });
  const { calls } = stubFetch((call) => {
    if (call.url === "/api/agents/a1/snapshot")
      return [
        200,
        makeSnapshot({ agent, gitStatus: { branch: "main", dirty: false }, ...snapshot }),
      ];
    if (call.url === "/api/agents/a1/rpc")
      return [200, { data: { text: "Build the thing", cancelled: false } }];
    if (call.url === "/api/agents/a1/git/diff")
      return [
        200,
        {
          oldRev: "abc1234",
          files: [
            {
              path: "notes.txt",
              status: "modified",
              binary: false,
              tooLarge: false,
              patch: gitPatch(),
            },
          ],
        },
      ];
    if (call.url === "/api/agents/a1/files") return [200, { files: [] }];
    return undefined;
  });
  const router = createAppRouter({ history: createMemoryHistory({ initialEntries: [path] }) });
  render(<App router={router} queryClient={createQueryClient()} />);
  if (attached) {
    sendFrame({
      type: "baseline",
      agents: [agent],
      sessions: [],
      branches: {},
      sidebar: { pinned: [], collapsed: [], mains: {} },
      prs: { [SESSION_FILE]: [makePr()] },
    });
  } else sendBaseline([agent]);
  return { router, calls };
}

const box = () => screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Message" });
const pane = () => screen.queryByRole("complementary", { name: "Review" });
const paneOpen = () => useReviewStore.getState().reviews.a1?.paneOpen ?? false;
const toggle = () => screen.getByRole("button", { name: /^Review(,|$)/ });
const selectedTab = (root: HTMLElement) =>
  within(root)
    .getAllByRole("tab")
    .find((tab) => tab.getAttribute("aria-selected") === "true")?.textContent;

/** The Changes section of `notes.txt` under `root`, expanded by default. */
function changedFile(root: HTMLElement) {
  return within(root).findByTestId("diff-file");
}

/** A click or tap on new line `line`'s number under `root`, once the view has rendered it. */
async function tap(root: HTMLElement, line: number) {
  const span = await waitFor(
    () => {
      const found = root.querySelector<HTMLElement>(`[data-line-new-num="${line}"]`);
      if (!found) throw new Error(`no new line ${line}`);
      return found;
    },
    { timeout: 3000 },
  );
  fireEvent.mouseDown(span);
  fireEvent.mouseUp(span);
}

describe("review pane on desktop", () => {
  it("the header's toggle opens the pane on its tab, the pane's tabs switch it, Close focuses the toggle", async () => {
    await renderApp("/agents/a1", { desktop: true });
    await waitFor(() => expect(box()).toBeEnabled());
    const user = userEvent.setup();
    expect(pane()).toBeNull();
    expect(toggle()).toHaveAttribute("aria-pressed", "false");
    expect(toggle()).toHaveAttribute("aria-controls", "review-pane");
    expect(screen.queryByRole("toolbar", { name: "Side panel" })).toBeNull();
    expect(screen.getByTestId("transcript-column")).toHaveClass("max-w-[46rem]");

    await user.click(toggle());
    const shown = await screen.findByRole("complementary", { name: "Review" });
    expect(shown).toHaveAttribute("id", "review-pane");
    expect(toggle()).toHaveAttribute("aria-pressed", "true");
    expect(selectedTab(shown)).toBe("Changes");
    // A panel of its own, `--pane-width` wide, its tabs a segmented control.
    expect(shown).toHaveClass("rounded-16", "w-(--pane-width)");
    expect(within(shown).getByRole("tablist")).toHaveClass("rounded-full", "bg-chip");
    expect(
      within(shown)
        .getAllByRole("tab")
        .map((tab) => tab.textContent),
    ).toEqual(["Changes", "Files", "Tree"]);
    expect(await within(shown).findByTestId("diff-file")).toHaveTextContent("notes.txt");
    expect(within(shown).getByRole("group", { name: /^Diff text size/ })).toBeInTheDocument();
    for (const column of ["transcript-column", "composer-column"]) {
      expect(screen.getByTestId(column)).toHaveClass("max-w-[46rem]", "lg:px-6");
    }

    await user.click(within(shown).getByRole("tab", { name: "Tree" }));
    expect(selectedTab(shown)).toBe("Tree");
    expect(within(shown).getByText("No messages yet.")).toBeInTheDocument();
    expect(within(shown).queryByRole("group", { name: /^Diff text size/ })).toBeNull();

    // The toggle closes it and reopens it on the tab last shown.
    await user.click(toggle());
    expect(pane()).toBeNull();
    await user.click(toggle());
    expect(selectedTab(await screen.findByRole("complementary", { name: "Review" }))).toBe("Tree");

    await user.click(screen.getByRole("button", { name: "Close pane" }));
    expect(pane()).toBeNull();
    expect(toggle()).toHaveFocus();

    // The header has no Tree link.
    const header = screen.getAllByRole("banner")[0] as HTMLElement;
    expect(within(header).queryByRole("link", { name: "Tree" })).toBeNull();
  });

  it("the pane offers a tab per open PR after Tree, and reopens on a persisted PR tab", async () => {
    useReviewStore.getState().openPane("a1", "pr:12");
    await reloadReviewState();

    await renderApp("/agents/a1", { desktop: true, attached: true });
    const shown = await screen.findByRole("complementary", { name: "Review" });
    await waitFor(() => expect(selectedTab(shown)).toBe("#12"));
    expect(
      within(shown)
        .getAllByRole("tab")
        .map((tab) => tab.textContent),
    ).toEqual(["Changes", "Files", "Tree", "#12"]);
    expect(await within(shown).findByTestId("pr-header")).toHaveTextContent("Speed up the parser");

    // Picking a tab sticks through closing and reopening from the toggle.
    const user = userEvent.setup();
    await user.click(within(shown).getByRole("tab", { name: "Changes" }));
    await user.click(toggle());
    expect(pane()).toBeNull();
    await user.click(toggle());
    expect(selectedTab(await screen.findByRole("complementary", { name: "Review" }))).toBe(
      "Changes",
    );
  });

  it("dots the toggle while the working tree is dirty", async () => {
    await renderApp("/agents/a1", {
      desktop: true,
      snapshot: { gitStatus: { branch: "main", dirty: true } },
    });
    await waitFor(() => expect(box()).toBeEnabled());
    const button = screen.getByRole("button", { name: "Review, uncommitted changes" });
    expect(within(button).getByTestId("pane-dirty")).toBeInTheDocument();
  });

  it("/diff toggles the pane on Changes", async () => {
    const { router } = await renderApp("/agents/a1", { desktop: true });
    await waitFor(() => expect(box()).toBeEnabled());
    const user = userEvent.setup();
    const run = async (command: string) => {
      await user.type(box(), command);
      await user.keyboard("{Escape}");
      await user.click(screen.getByRole("button", { name: "Send" }));
    };
    await run("/diff");
    expect(await screen.findByRole("complementary", { name: "Review" })).toBeInTheDocument();
    await run("/diff");
    await waitFor(() => expect(pane()).toBeNull());

    await run("/tree");
    const shown = await screen.findByRole("complementary", { name: "Review" });
    expect(selectedTab(shown)).toBe("Tree");
    await run("/diff");
    await waitFor(() => expect(selectedTab(shown)).toBe("Changes"));
    expect(router.state.location.pathname).toBe("/agents/a1");
  });

  it("/diff on a pane showing a PR tab switches to Changes", async () => {
    useReviewStore.getState().openPane("a1", "pr:12");
    await renderApp("/agents/a1", { desktop: true, attached: true });
    const shown = await screen.findByRole("complementary", { name: "Review" });
    await waitFor(() => expect(selectedTab(shown)).toBe("#12"));
    await waitFor(() => expect(box()).toBeEnabled());
    const user = userEvent.setup();
    await user.type(box(), "/diff");
    await user.keyboard("{Escape}");
    await user.click(screen.getByRole("button", { name: "Send" }));
    await waitFor(() => expect(selectedTab(shown)).toBe("Changes"));
    expect(pane()).toBe(shown);
  });

  it("outside a git repository, the pane shows Files with Changes disabled", async () => {
    await renderApp("/agents/a1", { desktop: true, snapshot: { gitStatus: null } });
    await waitFor(() => expect(box()).toBeEnabled());
    const user = userEvent.setup();
    await user.click(toggle());
    const shown = await screen.findByRole("complementary", { name: "Review" });
    expect(selectedTab(shown)).toBe("Files");
    const changes = within(shown).getByRole("tab", { name: "Changes" });
    expect(changes).toHaveAttribute("aria-disabled", "true");
    expect(changes).toHaveAttribute("title", "Not a git repository");

    await user.click(within(shown).getByRole("tab", { name: "Tree" }));
    await user.click(changes);
    expect(selectedTab(shown)).toBe("Tree");
    changes.focus();
    await user.keyboard("{Enter}");
    expect(selectedTab(shown)).toBe("Tree");
  });

  it("counts a folder whose git status isn't read yet as a repository", async () => {
    useReviewStore.getState().openPane("a1");
    const starting = makeAgent({ id: "a1", status: "starting" });
    await renderApp("/agents/a1", {
      desktop: true,
      snapshot: { agent: starting, gitStatus: undefined },
    });
    const shown = await screen.findByRole("complementary", { name: "Review" });
    expect(selectedTab(shown)).toBe("Changes");
    expect(within(shown).getByRole("tab", { name: "Changes" })).not.toHaveAttribute(
      "aria-disabled",
    );
  });

  it("keeps Changes disabled once the agent outside a repository exits", async () => {
    useReviewStore.getState().openPane("a1");
    const exited = makeAgent({ id: "a1", status: "exited" });
    await renderApp("/agents/a1", { desktop: true, snapshot: { agent: exited, gitStatus: null } });
    const shown = await screen.findByRole("complementary", { name: "Review" });
    expect(selectedTab(shown)).toBe("Files");
    expect(within(shown).getByRole("tab", { name: "Changes" })).toHaveAttribute(
      "aria-disabled",
      "true",
    );
  });

  it("the open pane and its tab survive a reload", async () => {
    await renderApp("/agents/a1", { desktop: true });
    await waitFor(() => expect(box()).toBeEnabled());
    const user = userEvent.setup();
    await user.click(toggle());
    await user.click(await screen.findByRole("tab", { name: "Files" }));
    cleanup();
    await reloadReviewState();

    await renderApp("/agents/a1", { desktop: true });
    const shown = await screen.findByRole("complementary", { name: "Review" });
    expect(selectedTab(shown)).toBe("Files");
  });

  it("the tree URL opens the pane on Tree and replaces itself with the conversation", async () => {
    const { router } = await renderApp("/agents/a1/tree", { desktop: true });
    const shown = await screen.findByRole("complementary", { name: "Review" });
    expect(selectedTab(shown)).toBe("Tree");
    expect(router.state.location.pathname).toBe("/agents/a1");
    expect(router.history.length).toBe(1);
    expect(screen.queryByRole("link", { name: "Back to conversation" })).toBeNull();
  });

  it("forking from the pane's tree keeps the pane open", async () => {
    useReviewStore.getState().openPane("a1", "tree");
    const entry = {
      type: "message",
      id: "u1",
      parentId: null,
      timestamp: new Date(0).toISOString(),
      message: { role: "user", content: "Build the thing", timestamp: 0 },
    } as unknown as SessionEntry;
    const { router } = await renderApp("/agents/a1", {
      desktop: true,
      snapshot: { transcript: { entries: [entry], leafId: "u1" } },
    });
    await waitFor(() => expect(box()).toBeEnabled());
    const shown = await screen.findByRole("complementary", { name: "Review" });
    const user = userEvent.setup();
    await user.click(await within(shown).findByText("Build the thing"));
    await user.click(within(shown).getByRole("button", { name: /Fork from here/ }));
    await waitFor(() => expect(box()).toHaveValue("Build the thing"));
    expect(router.state.location.pathname).toBe("/agents/a1");
    expect(pane()).toBe(shown);
    expect(selectedTab(shown)).toBe("Tree");
  });

  it("the diff URL opens the pane and replaces itself with the conversation", async () => {
    const { router } = await renderApp("/agents/a1/diff", { desktop: true });
    expect(await screen.findByRole("complementary", { name: "Review" })).toBeInTheDocument();
    expect(router.state.location.pathname).toBe("/agents/a1");
    expect(router.history.length).toBe(1);
    expect(paneOpen()).toBe(true);
  });

  it("a click on a line in the pane lands in the composer", async () => {
    useReviewStore.getState().openPane("a1");
    await renderApp("/agents/a1", { desktop: true });
    await waitFor(() => expect(box()).toBeEnabled());
    const shown = await screen.findByRole("complementary", { name: "Review" });
    await tap(await changedFile(shown), 2);
    expect(box()).toHaveValue("@notes.txt:2 ");
    expect(box()).toHaveFocus();
  });
});

describe("review page on phones", () => {
  it("shows no pane; the session sheet's Review changes opens the page with its tabs", async () => {
    useReviewStore.getState().openPane("a1");
    const { router, calls } = await renderApp("/agents/a1", {
      desktop: false,
      snapshot: { gitStatus: { branch: "main", dirty: true } },
    });
    await waitFor(() => expect(box()).toBeEnabled());
    expect(pane()).toBeNull();
    expect(screen.queryByRole("button", { name: /^Toggle side pane/ })).toBeNull();

    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "Session menu" }));
    const sheet = await screen.findByTestId("session-sheet");
    expect(within(sheet).getByRole("img", { name: "uncommitted changes" })).toBeInTheDocument();
    await user.click(within(sheet).getByRole("button", { name: "Review changes" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/a1/diff"));
    // The sheet's history entry became the page's.
    expect(router.history.location.state.__TSR_index).toBe(1);
    expect(await screen.findByTestId("diff-file")).toHaveTextContent("notes.txt");

    await user.click(screen.getByRole("tab", { name: "Files" }));
    expect(screen.getByRole("tab", { name: "Files" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByText("Type to search files")).toBeInTheDocument();
    await user.type(screen.getByRole("combobox", { name: "Search files" }), "notes");
    await waitFor(() =>
      expect(calls.some((call) => call.url === "/api/agents/a1/files")).toBe(true),
    );
    expect(pane()).toBeNull();
  });

  it("the page offers Changes, Files and the open PRs' tabs", async () => {
    await renderApp("/agents/a1/diff", { desktop: false, attached: true });
    await waitFor(() =>
      expect(screen.getAllByRole("tab").map((tab) => tab.textContent)).toEqual([
        "Changes",
        "Files",
        "#12",
      ]),
    );
    await userEvent.setup().click(screen.getByRole("tab", { name: "#12" }));
    expect(await screen.findByTestId("pr-header")).toHaveTextContent("Speed up the parser");
  });

  it("the page offers Changes and Files, showing Changes for the pane's Tree", async () => {
    useReviewStore.getState().openPane("a1", "tree");
    await renderApp("/agents/a1/diff", { desktop: false });
    const tabs = await screen.findAllByRole("tab");
    expect(tabs.map((tab) => tab.textContent)).toEqual(["Changes", "Files"]);
    expect(screen.getByRole("tab", { name: "Changes" })).toHaveAttribute("aria-selected", "true");
    expect(await screen.findByTestId("diff-file")).toHaveTextContent("notes.txt");
  });

  it("outside a git repository, the page shows Files with Changes disabled", async () => {
    await renderApp("/agents/a1/diff", { desktop: false, snapshot: { gitStatus: null } });
    expect(await screen.findByRole("tab", { name: "Changes" })).toHaveAttribute(
      "aria-disabled",
      "true",
    );
    expect(screen.getByRole("tab", { name: "Files" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("combobox", { name: "Search files" })).toBeInTheDocument();
  });

  it("Add to chat returns to the conversation with the reference in the draft", async () => {
    const { router } = await renderApp("/agents/a1/diff", { desktop: false });
    const row = await changedFile(await screen.findByRole("tabpanel"));
    await tap(row, 1);
    expect(screen.getByRole("toolbar", { name: "Line selection" })).toHaveTextContent(
      "Tap the last line",
    );
    await tap(row, 2);
    const bar = screen.getByRole("toolbar", { name: "Line selection" });
    expect(bar).toHaveTextContent("@notes.txt:1-2");
    await userEvent.setup().click(within(bar).getByRole("button", { name: "Add to chat" }));

    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/a1"));
    await waitFor(() => expect(box()).toHaveValue("@notes.txt:1-2 "));
    expect(useDrafts.getState().drafts.a1?.text).toBe("@notes.txt:1-2 ");
    // Opened on the page, the conversation takes its entry.
    expect(router.history.length).toBe(1);
  });

  it("Add to chat goes back to the conversation it came from", async () => {
    const { router } = await renderApp("/agents/a1", { desktop: false });
    await act(() => router.navigate({ to: "/agents/$agentId/diff", params: { agentId: "a1" } }));
    const row = await changedFile(await screen.findByRole("tabpanel"));
    await tap(row, 1);
    await tap(row, 1);
    const bar = screen.getByRole("toolbar", { name: "Line selection" });
    await userEvent.setup().click(within(bar).getByRole("button", { name: "Add to chat" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/a1"));
    expect(router.history.location.state.__TSR_index).toBe(0);
    await waitFor(() => expect(box()).toHaveValue("@notes.txt:1 "));
  });
});
