import type { GitFileDiff, GitStatus, PrAttachments } from "@pi-code/protocol";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
} from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { toast } from "sonner";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { loadedDiff, stubCanvas } from "@/components/diff/testing";
import { useReviewStore } from "@/features/review/review-state";
import { DeleteConversationProvider } from "@/features/sessions/delete-conversation";
import { DESKTOP_QUERY } from "@/lib/use-media-query";
import { ConversationStoreProvider, LiveRegistryProvider } from "@/store/context";
import { LiveRegistry } from "@/store/live-registry";
import { stubMatchMedia } from "@/test/dom-stubs";
import { makeAgent, makePr } from "@/test/fixtures";
import { type FetchCall, hydratedStore, stubFetch } from "@/test/render";
import { fixtureEditPatch } from "@/tools/testing";
import { DiffScreen } from "./diff-screen";

const editPatch = fixtureEditPatch;

const gitPatch = () => `diff --git a/notes.txt b/notes.txt\nindex 1..2 100644\n${editPatch()}`;

/** The conversation's session file, which `prs` may give open PRs. */
const SESSION_FILE = "/sessions/s.jsonl";

/**
 * The page for `agentId`, its conversation with `prs` open, in a git repository unless
 * `gitStatus` is null.
 */
async function renderScreen(
  agentId = "a1",
  prs: PrAttachments = {},
  gitStatus: GitStatus | null = { branch: "main", dirty: false },
) {
  const store = hydratedStore({
    agent: makeAgent({ id: agentId, sessionFile: SESSION_FILE }),
    gitStatus,
  });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const registry = new LiveRegistry(client);
  registry.live.setState({ prs });
  const rootRoute = createRootRoute({
    component: () => (
      <LiveRegistryProvider registry={registry}>
        <DeleteConversationProvider>
          <ConversationStoreProvider store={store}>
            <Outlet />
          </ConversationStoreProvider>
        </DeleteConversationProvider>
      </LiveRegistryProvider>
    ),
  });
  const conversation = createRoute({
    getParentRoute: () => rootRoute,
    path: "/agents/$agentId",
    component: () => <p>conversation</p>,
  });
  const diff = createRoute({
    getParentRoute: () => rootRoute,
    path: "/agents/$agentId/diff",
    component: DiffScreen,
  });
  const tree = createRoute({
    getParentRoute: () => rootRoute,
    path: "/agents/$agentId/tree",
    component: () => <p>tree</p>,
  });
  const router = createRouter({
    routeTree: rootRoute.addChildren([conversation, diff, tree]),
    history: createMemoryHistory({ initialEntries: [`/agents/${agentId}/diff`] }),
  });
  await router.load();
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
  return router;
}

const file = (patch: Partial<GitFileDiff>): GitFileDiff => ({
  path: "notes.txt",
  status: "modified",
  binary: false,
  tooLarge: false,
  ...patch,
});

const urls = (calls: FetchCall[]) => calls.map((call) => call.url);

beforeAll(stubCanvas);
beforeEach(() => {
  stubMatchMedia(() => false);
});
afterEach(() => vi.unstubAllGlobals());

describe("DiffScreen", () => {
  it("lists files with status and counts, every patch expanded", async () => {
    const { calls } = stubFetch(() => [
      200,
      {
        files: [
          file({ patch: gitPatch() }),
          file({
            path: "new.ts",
            status: "untracked",
            patch: "--- /dev/null\n+++ b/new.ts\n@@ -0,0 +1,2 @@\n+a\n+b\n",
          }),
          file({ path: "b.ts", oldPath: "a.ts", status: "renamed", patch: "" }),
        ],
      },
    ]);
    await renderScreen("agent-7");
    const rows = await screen.findAllByTestId("diff-file");
    expect(calls).toEqual([
      { url: "/api/agents/agent-7/git/diff", search: "", method: "GET", body: undefined },
    ]);
    expect(rows).toHaveLength(3);
    expect(screen.getByText("3 files")).toBeInTheDocument();
    const [notes, added, renamed] = rows as [HTMLElement, HTMLElement, HTMLElement];
    expect(within(notes).getByTitle("Modified")).toHaveTextContent("M");
    expect(notes).toHaveTextContent("+1 −1");
    expect(within(added).getByTitle("Untracked")).toHaveTextContent("U");
    expect(added).toHaveTextContent("+2 −0");
    expect(within(renamed).getByTitle("a.ts → b.ts")).toBeInTheDocument();

    // Every file starts expanded.
    expect(await loadedDiff(notes)).toHaveTextContent("I like banana bread.");
    expect(within(renamed).getByText("No textual changes.")).toBeInTheDocument();
  });

  it("heads the page with Changes and its totals, and ⋮ for the session sheet", async () => {
    stubFetch(() => [200, { files: [file({ patch: gitPatch() })] }]);
    await renderScreen();
    expect(await screen.findByTestId("diff-file")).toBeInTheDocument();
    const header = screen.getByTestId("phone-header");
    expect(within(header).getByRole("heading", { level: 1 })).toHaveTextContent("Changes");
    expect(header).toHaveTextContent("+1 −1");
    const tabs = screen.getByRole("tablist", { name: "Review" });
    expect(tabs).toHaveClass("rounded-full");
    await userEvent.setup().click(within(header).getByRole("button", { name: "Session menu" }));
    expect(await screen.findByTestId("session-sheet")).toBeInTheDocument();
  });

  it("Review changes from the session sheet pops the sheet's entry, adding none", async () => {
    stubFetch(() => [200, { files: [] }]);
    const router = await renderScreen();
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Session menu" }));
    const sheet = await screen.findByTestId("session-sheet");
    expect(router.history.location.state.__TSR_index).toBe(1);
    await user.click(within(sheet).getByRole("button", { name: "Review changes" }));
    await waitFor(() => expect(screen.queryByTestId("session-sheet")).toBeNull());
    await waitFor(() => expect(router.history.location.state.__TSR_index).toBe(0));
    expect(router.state.location.pathname).toBe("/agents/a1/diff");
    expect(router.history.location.state.sheet).toBeUndefined();
  });

  it("Session tree from the session sheet takes the sheet's entry, marked as above the review page", async () => {
    stubFetch(() => [200, { files: [] }]);
    const router = await renderScreen();
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Session menu" }));
    const sheet = await screen.findByTestId("session-sheet");
    await user.click(within(sheet).getByRole("button", { name: "Session tree" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/a1/tree"));
    expect(router.history.location.state.aboveReview).toBe(true);
    expect(router.history.location.state.sheet).toBeUndefined();
    expect(router.history.location.state.__TSR_index).toBe(1);
  });

  it("leaves a zero side out of the header's totals", async () => {
    stubFetch(() => [
      200,
      {
        files: [
          file({
            path: "new.ts",
            status: "untracked",
            patch: "--- /dev/null\n+++ b/new.ts\n@@ -0,0 +1,2 @@\n+a\n+b\n",
          }),
        ],
      },
    ]);
    await renderScreen();
    expect(await screen.findByTestId("diff-file")).toBeInTheDocument();
    const header = screen.getByTestId("phone-header");
    expect(header).toHaveTextContent("+2");
    expect(header).not.toHaveTextContent("−");
  });

  it("binary and too-large files", async () => {
    stubFetch(() => [
      200,
      {
        files: [
          file({ path: "logo.png", binary: true }),
          file({ path: "dump.sql", tooLarge: true }),
        ],
      },
    ]);
    await renderScreen();
    const [binary, large] = (await screen.findAllByTestId("diff-file")) as [
      HTMLElement,
      HTMLElement,
    ];
    expect(binary).toHaveTextContent("binary");
    expect(large).toHaveTextContent("too large");
    expect(within(binary).getByText("Binary file, no text diff.")).toBeInTheDocument();
    expect(within(large).getByText(/too large to show here/)).toBeInTheDocument();
  });

  it("outside a git repository, shows Files with Changes disabled", async () => {
    const { calls } = stubFetch(() => [200, { files: [] }]);
    await renderScreen("a1", {}, null);
    expect(screen.getByRole("tab", { name: "Files" })).toHaveAttribute("aria-selected", "true");
    const changes = screen.getByRole("tab", { name: "Changes" });
    expect(changes).toHaveAttribute("aria-disabled", "true");
    expect(changes).toHaveAttribute("title", "Not a git repository");
    await userEvent.setup().click(changes);
    expect(screen.getByRole("combobox", { name: "Search files" })).toBeInTheDocument();
    expect(urls(calls).filter((url) => url.endsWith("/git/diff"))).toEqual([]);
  });

  it("clean working tree, refresh refetches", async () => {
    let files: GitFileDiff[] = [];
    const { calls } = stubFetch(() => [200, { files }]);
    await renderScreen();
    expect(await screen.findByText(/No changes/)).toBeInTheDocument();
    files = [file({ patch: gitPatch() })];
    await userEvent.setup().click(screen.getByRole("button", { name: "Refresh" }));
    expect(await screen.findByTestId("diff-file")).toBeInTheDocument();
    expect(urls(calls).filter((url) => url.endsWith("/git/diff"))).toHaveLength(2);
  });

  it("refresh in branch mode refetches the branches and the diff", async () => {
    useReviewStore.getState().setDiffMode("a1", { mode: "branch" });
    const { calls } = stubFetch((call) =>
      call.url === "/api/agents/a1/git/branches"
        ? [200, { branches: ["main"], defaultBranch: "main" }]
        : [200, { files: [] }],
    );
    await renderScreen();
    expect(await screen.findByText("No changes against main")).toBeInTheDocument();
    await userEvent.setup().click(screen.getByRole("button", { name: "Refresh" }));
    await waitFor(() =>
      expect(urls(calls).sort()).toEqual([
        "/api/agents/a1/git/branches",
        "/api/agents/a1/git/branches",
        "/api/agents/a1/git/diff",
        "/api/agents/a1/git/diff",
      ]),
    );
  });

  it("refresh on the Files tab refetches the open file, then the search", async () => {
    useReviewStore.getState().setFilesQuery("a1", "a");
    useReviewStore.getState().openFile("a1", "a.ts");
    const { calls } = stubFetch((call) =>
      call.url === "/api/agents/a1/files/content"
        ? [200, { path: "a.ts", content: "one\n", binary: false, tooLarge: false }]
        : [200, { files: ["a.ts"] }],
    );
    await renderScreen();
    const user = userEvent.setup();
    await waitFor(() => expect(urls(calls)).toEqual(["/api/agents/a1/files/content"]));
    await user.click(screen.getByRole("button", { name: "Refresh" }));
    await waitFor(() => expect(urls(calls)).toHaveLength(2));
    await user.click(screen.getByRole("button", { name: "Back to search" }));
    await screen.findByRole("option", { name: "a.ts" });
    await user.click(screen.getByRole("button", { name: "Refresh" }));
    await waitFor(() =>
      expect(urls(calls)).toEqual([
        "/api/agents/a1/files/content",
        "/api/agents/a1/files/content",
        "/api/agents/a1/files",
        "/api/agents/a1/files",
      ]),
    );
  });

  it("other errors offer a retry; back link goes to the conversation", async () => {
    let fail = true;
    stubFetch(() =>
      fail ? [500, { error: { code: "internal", message: "git crashed" } }] : [200, { files: [] }],
    );
    const router = await renderScreen("a9");
    // One automatic retry (after ~1s) before the error shows.
    expect(
      await screen.findByText(/Couldn't load the diff: git crashed/, {}, { timeout: 4000 }),
    ).toBeInTheDocument();
    fail = false;
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByText(/No changes/)).toBeInTheDocument();
    await user.click(screen.getByRole("link", { name: "Back to conversation" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/a9"));
  });

  it("switches between the Changes and Files tabs", async () => {
    stubFetch(() => [200, { files: [] }]);
    await renderScreen();
    const user = userEvent.setup();
    expect(await screen.findByText(/No changes/)).toBeInTheDocument();
    await user.click(screen.getByRole("tab", { name: "Files" }));
    expect(screen.getByRole("tab", { name: "Files" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("combobox", { name: "Search files" })).toBeInTheDocument();
    expect(useReviewStore.getState().reviews.a1?.tab).toBe("files");
    await user.click(screen.getByRole("tab", { name: "Changes" }));
    expect(await screen.findByText(/No changes/)).toBeInTheDocument();
  });

  it("shows a tab per open PR: its header, title, description and pinned diff", async () => {
    const pr = makePr();
    const { calls } = stubFetch(() => [
      200,
      { files: [file({ patch: gitPatch() })], oldRev: "aaaaaaa", newRev: "bbbbbbb" },
    ]);
    await renderScreen("p1", { [SESSION_FILE]: [pr, makePr({ number: 7, title: "Other" })] });
    const tab = await screen.findByRole("tab", { name: "#12" });
    expect(screen.getAllByRole("tab").map((tab) => tab.textContent)).toEqual([
      "Changes",
      "Files",
      "#12",
      "#7",
    ]);
    expect(tab).toHaveAttribute("title", "Speed up the parser");

    // A segment of the page's segmented control, as the static tabs are.
    expect(tab.parentElement).toHaveClass("rounded-full");
    expect(tab.parentElement).not.toHaveClass("rounded-md");

    await userEvent.setup().click(tab);
    expect(useReviewStore.getState().reviews.p1?.tab).toBe("pr:12");
    expect(tab.parentElement).toHaveAttribute("data-selected", "true");
    expect(await screen.findByTestId("diff-file")).toBeInTheDocument();
    expect(calls.map((call) => call.url + call.search)).toContain("/api/agents/p1/git/diff?pr=12");
    const header = screen.getByTestId("pr-header");
    expect(within(header).getByRole("link", { name: "#12" })).toHaveAttribute("href", pr.url);
    expect(within(header).getByRole("link", { name: "Open on GitHub" })).toHaveAttribute(
      "href",
      pr.url,
    );
    expect(header).not.toHaveTextContent("Outdated");
    const description = screen.getByRole("region", { name: "Description" });
    expect(within(description).getByRole("heading", { name: "Speed up the parser" })).toBeVisible();
    expect(within(description).getByText("faster")).toHaveAttribute("data-streamdown", "strong");
  });

  it("says when a PR has no description, and offers Refresh when it's outdated", async () => {
    useReviewStore.getState().setTab("p1", "pr:12");
    const { calls } = stubFetch((call) =>
      call.url.endsWith("/refresh") ? [200, { pr: makePr() }] : [200, { files: [] }],
    );
    await renderScreen("p1", {
      [SESSION_FILE]: [makePr({ body: " ", remoteHeadSha: "c".repeat(40), state: "merged" })],
    });
    expect(await screen.findByText("No changes in this PR")).toBeInTheDocument();
    expect(screen.getByText("No description")).toBeInTheDocument();
    const header = screen.getByTestId("pr-header");
    expect(header).toHaveTextContent("Merged");
    await userEvent.setup().click(within(header).getByRole("button", { name: "Refresh" }));
    await waitFor(() =>
      expect(calls.map((call) => call.url)).toContain("/api/agents/p1/prs/12/refresh"),
    );
  });

  it("closes a PR from its tab, falling back to Changes", async () => {
    useReviewStore.getState().setTab("p1", "pr:12");
    const { calls } = stubFetch(() => [200, { files: [] }]);
    await renderScreen("p1", { [SESSION_FILE]: [makePr()] });
    expect(await screen.findByText("No changes in this PR")).toBeInTheDocument();
    await userEvent.setup().click(screen.getByRole("button", { name: "Close #12" }));
    await waitFor(() =>
      expect(calls.find((call) => call.method === "DELETE")?.url).toBe("/api/agents/p1/prs/12"),
    );
    expect(useReviewStore.getState().reviews.p1?.tab).toBe("changes");
  });

  it("keeps a PR's tab and toasts why closing it failed", async () => {
    useReviewStore.getState().setTab("p1", "pr:12");
    const error = vi.spyOn(toast, "error").mockImplementation(() => "");
    stubFetch((call) =>
      call.method === "DELETE"
        ? [409, { error: { code: "agent_busy", message: "the agent has no session yet" } }]
        : [200, { files: [] }],
    );
    await renderScreen("p1", { [SESSION_FILE]: [makePr()] });
    expect(await screen.findByText("No changes in this PR")).toBeInTheDocument();
    await userEvent.setup().click(screen.getByRole("button", { name: "Close #12" }));
    await waitFor(() =>
      expect(error).toHaveBeenCalledWith("Couldn't close #12: the agent has no session yet"),
    );
    expect(useReviewStore.getState().reviews.p1?.tab).toBe("pr:12");
    expect(screen.getByRole("button", { name: "Close #12" })).toBeEnabled();
    error.mockRestore();
  });

  it("shows a stored PR tab whose PR isn't open as Changes", async () => {
    useReviewStore.getState().setTab("a1", "pr:12");
    stubFetch(() => [200, { files: [] }]);
    await renderScreen();
    expect(await screen.findByText(/No changes/)).toBeInTheDocument();
    expect(screen.getAllByRole("tab").map((tab) => tab.textContent)).toEqual(["Changes", "Files"]);
    expect(screen.getByRole("tab", { name: "Changes" })).toHaveAttribute("aria-selected", "true");
  });

  it("on desktop opens the review pane and replaces itself with the conversation", async () => {
    stubMatchMedia((query) => query === DESKTOP_QUERY);
    const { calls } = stubFetch(() => [200, { files: [] }]);
    const router = await renderScreen("a3");
    expect(await screen.findByText("conversation")).toBeInTheDocument();
    expect(router.state.location.pathname).toBe("/agents/a3");
    expect(router.history.length).toBe(1);
    expect(useReviewStore.getState().reviews.a3?.paneOpen).toBe(true);
    expect(calls).toEqual([]);
  });

  it("on desktop opens the pane on Changes when the pane would show Tree", async () => {
    stubMatchMedia((query) => query === DESKTOP_QUERY);
    useReviewStore.getState().setTab("a3", "tree");
    stubFetch(() => [200, { files: [] }]);
    await renderScreen("a3");
    expect(await screen.findByText("conversation")).toBeInTheDocument();
    expect(useReviewStore.getState().reviews.a3).toMatchObject({ paneOpen: true, tab: "changes" });
  });
});
