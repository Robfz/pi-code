import {
  type AgentInfo,
  initialLiveState,
  type RepoLayout,
  type StreamedSession,
} from "@pi-code/protocol";
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { toast } from "sonner";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ActionSheets } from "@/features/conversation/action-sheets";
import { useConversationUi } from "@/features/conversation/conversation-ui";
import { useReviewStore } from "@/features/review/review-state";
import { agentStatus } from "@/lib/agent-status";
import { queryKeys } from "@/lib/query-client";
import { DESKTOP_QUERY } from "@/lib/use-media-query";
import { stubMatchMedia } from "@/test/dom-stubs";
import { makeAgent } from "@/test/fixtures";
import { type FetchCall, hydratedStore, renderWithStore, stubFetch } from "@/test/render";
import { DesktopConversationHeader, runStatus } from "./conversation-header";

const REPO = "/home/me/pi-code";
const CWD = `${REPO}/wt`;
const layout: RepoLayout = { repo: REPO, role: "worktree", main: `${REPO}/main`, worktrees: REPO };

const current = makeAgent({
  id: "a1",
  cwd: CWD,
  layout,
  sessionName: "Refresh mobile composer",
  sessionFile: "/s/a1.jsonl",
});
const session: StreamedSession = {
  id: "s1",
  file: "/s/a1.jsonl",
  cwd: CWD,
  layout,
  createdAt: "2026-01-01T00:00:00.000Z",
};

async function renderHeader({
  agent = current,
  running = false,
  dirty = false,
  handler,
}: {
  agent?: AgentInfo;
  running?: boolean;
  dirty?: boolean;
  handler?: (call: FetchCall) => [number, unknown] | undefined;
} = {}) {
  const { calls } = stubFetch(
    (call) =>
      handler?.(call) ??
      (call.url === "/api/agents/a1/git/diff" ? [200, { oldRev: "abc", files: [] }] : undefined),
  );
  const live = initialLiveState();
  const store = hydratedStore({
    agent,
    gitStatus: { branch: "mobile-ui-changes", dirty },
    live: running ? { ...live, run: { ...live.run, active: true, startedAt: 0 } } : live,
  });
  const result = await renderWithStore(
    <>
      <DesktopConversationHeader />
      <ActionSheets />
    </>,
    store,
  );
  act(() =>
    result.registry.live.setState({
      loaded: true,
      agents: { [agent.id]: agent },
      sessions: [session],
    }),
  );
  await result.router.navigate({ to: "/agents/$agentId", params: { agentId: agent.id } });
  return { ...result, store, calls, user: userEvent.setup() };
}

const header = () => screen.getByRole("banner");
const menu = async (user: ReturnType<typeof userEvent.setup>) => {
  await user.click(screen.getByRole("button", { name: "Session menu" }));
  return screen.findByTestId("session-menu");
};
const item = (name: string) => screen.getByRole("menuitem", { name: new RegExp(`^${name}`) });

beforeEach(() => {
  stubMatchMedia((query) => query === DESKTOP_QUERY);
  useReviewStore.setState({ reviews: {} });
  useConversationUi.getState().reset();
});

afterEach(() => vi.unstubAllGlobals());

describe("runStatus", () => {
  it.each<[boolean, AgentInfo["attention"], string | undefined]>([
    [true, "none", "Working"],
    [false, "input", "Waiting for you"],
    // Needs input wins over a running run: the run is waiting on the user.
    [true, "input", "Waiting for you"],
    [false, "failed", "Failed"],
    [true, "failed", "Working"],
    [false, "finished", undefined],
    [false, "none", undefined],
  ])("working %s, attention %s → %s", (working, attention, text) => {
    const agent = makeAgent({ id: "a1", attention });
    expect(runStatus(agentStatus(agent, working))?.text).toBe(text);
  });
});

describe("DesktopConversationHeader", () => {
  it("shows the title, then folder · branch, as the window's title bar", async () => {
    await renderHeader({ dirty: true });
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Refresh mobile composer");
    expect(header()).toHaveClass("titlebar", "h-15");
    // The title starts on the transcript column's left edge.
    expect(header().className).toMatch(
      /--titlebar-pad-left:calc\(max\(0px,\(100%-46rem\)\/2\)\+1\.5rem\)/,
    );
    const place = screen.getByTestId("header-place");
    expect(place).toHaveTextContent("pi-code·mobile-ui-changes");
    // The dirty mark is muted, never amber.
    expect(within(place).getByTestId("status-dirty")).toHaveClass("bg-muted-foreground");
    expect(screen.queryByTestId("run-status")).toBeNull();
  });

  it("shows Working with the accent dots while the run is active", async () => {
    await renderHeader({ running: true });
    const status = screen.getByTestId("run-status");
    expect(status).toHaveTextContent("Working");
    expect(status.querySelector('[data-slot="working-dots"]')).not.toBeNull();
  });

  it("shows Waiting for you in amber while the agent needs input", async () => {
    await renderHeader({ agent: { ...current, attention: "input" } });
    expect(screen.getByTestId("run-status")).toHaveTextContent("Waiting for you");
    expect(screen.getByTestId("run-status")).toHaveClass("text-status-input-text");
  });

  it("shows Failed in red after a failed run", async () => {
    await renderHeader({ agent: { ...current, attention: "failed" } });
    expect(screen.getByTestId("run-status")).toHaveTextContent("Failed");
    expect(screen.getByTestId("run-status")).toHaveClass("text-status-error-text");
  });

  it("toggles the review pane, accent-soft while open, leaving out the folder meanwhile", async () => {
    const { user } = await renderHeader();
    const toggle = screen.getByRole("button", { name: "Review" });
    expect(toggle).toHaveAttribute("aria-pressed", "false");
    expect(toggle).toHaveAttribute("aria-controls", "review-pane");
    await user.click(toggle);
    expect(useReviewStore.getState().reviews.a1?.paneOpen).toBe(true);
    expect(toggle).toHaveAttribute("aria-pressed", "true");
    expect(toggle).toHaveClass("bg-brand-soft", "text-brand-text");
    expect(screen.getByTestId("header-place")).toHaveTextContent(/^mobile-ui-changes$/);
    await user.click(toggle);
    expect(useReviewStore.getState().reviews.a1?.paneOpen).toBe(false);
  });

  it("counts the changed files while the pane is open, else dots a dirty working tree", async () => {
    const file = (path: string) => ({ path, status: "modified", binary: false, tooLarge: false });
    let files = [file("a.ts"), file("b.ts"), file("c.ts")];
    const { queryClient, store, user } = await renderHeader({
      dirty: true,
      handler: (call) =>
        call.url === "/api/agents/a1/git/diff" ? [200, { oldRev: "abc", files }] : undefined,
    });
    // Closed, a diff in the cache doesn't count: it may be stale.
    act(() =>
      queryClient.setQueryData(queryKeys.gitDiff("a1", "uncommitted"), { oldRev: "abc", files }),
    );
    await user.click(screen.getByRole("button", { name: "Review, uncommitted changes" }));
    const toggle = await screen.findByRole("button", { name: "Review, 3 changed files" });
    expect(within(toggle).getByTestId("review-count")).toHaveTextContent("3");
    expect(screen.queryByTestId("pane-dirty")).toBeNull();

    // A git refresh while open refetches the diff: the count follows.
    files = [file("a.ts")];
    await act(() => queryClient.invalidateQueries({ queryKey: queryKeys.gitDiffs("a1") }));
    await screen.findByRole("button", { name: "Review, 1 changed file" });

    // Closed, the dot stands for the changes; after a commit, nothing does.
    await user.click(toggle);
    expect(screen.getByRole("button", { name: "Review, uncommitted changes" })).toContainElement(
      screen.getByTestId("pane-dirty"),
    );
    act(() => store.setState({ gitStatus: { branch: "mobile-ui-changes", dirty: false } }));
    expect(screen.getByRole("button", { name: "Review" })).toHaveTextContent(/^Review$/);
  });
});

describe("DesktopConversationHeader's ⋮ menu", () => {
  it("lists the session sheet's actions, Delete set apart; Stop run with its key only while running", async () => {
    const { user } = await renderHeader();
    const list = await menu(user);
    expect(
      within(list)
        .getAllByRole("menuitem")
        .map((i) => i.textContent),
    ).toEqual([
      "Review changes",
      "Session tree",
      "Fork",
      "Rename",
      "Compact",
      "New conversation in this folder",
      "Settings",
      "Delete conversation",
    ]);
    expect(item("Delete conversation")).toHaveAttribute("data-variant", "destructive");
  });

  it("ends with Stop run and its Esc while the run is active, which aborts it", async () => {
    const { user, calls } = await renderHeader({ running: true });
    await menu(user);
    const stop = item("Stop run");
    expect(stop).toHaveTextContent("Stop runEsc");
    expect(stop).toHaveAttribute("data-variant", "destructive");
    await user.click(stop);
    await waitFor(() =>
      expect(calls.find((c) => c.url === "/api/agents/a1/rpc")?.body).toEqual({ type: "abort" }),
    );
  });

  it("opens the review pane on Changes and on Tree", async () => {
    const { user } = await renderHeader();
    useReviewStore.getState().setTab("a1", "files");
    await menu(user);
    await user.click(item("Review changes"));
    expect(useReviewStore.getState().reviews.a1).toMatchObject({ paneOpen: true, tab: "changes" });
    await menu(user);
    await user.click(item("Session tree"));
    expect(useReviewStore.getState().reviews.a1).toMatchObject({ paneOpen: true, tab: "tree" });
  });

  it.each([
    ["Fork", "fork"],
    ["Rename", "rename"],
    ["Compact", "compact"],
  ])("%s opens its action sheet", async (name, kind) => {
    const { user } = await renderHeader();
    await menu(user);
    await user.click(item(name));
    expect(useConversationUi.getState().sheet).toEqual({ agentId: "a1", kind });
  });

  it("starts a conversation in the folder, and goes to Settings", async () => {
    const { user, calls, router } = await renderHeader({
      handler: (call) =>
        call.url === "/api/agents" && call.method === "POST"
          ? [201, { agent: makeAgent({ id: "n1", cwd: CWD, status: "starting" }) }]
          : undefined,
    });
    await menu(user);
    await user.click(item("New conversation in this folder"));
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/n1"));
    expect(calls.find((c) => c.url === "/api/agents")?.body).toEqual({ cwd: CWD });

    await router.navigate({ to: "/agents/$agentId", params: { agentId: "a1" } });
    await menu(user);
    await user.click(item("Settings"));
    await waitFor(() => expect(router.state.location.pathname).toBe("/settings"));
  });

  it("asks before deleting, then trashes the session file and leaves for the folder", async () => {
    const { calls, router, user } = await renderHeader({
      handler: (call) => (call.method === "DELETE" ? [204, null] : undefined),
    });
    await menu(user);
    await user.click(item("Delete conversation"));
    const dialog = await screen.findByRole("dialog", { name: "Delete Refresh mobile composer?" });
    await user.click(within(dialog).getByRole("button", { name: "Delete" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/folder"));
    expect(router.state.location.search).toEqual({ cwd: CWD });
    expect(calls.filter((c) => c.method === "DELETE").map((c) => [c.url, c.body])).toEqual([
      ["/api/sessions", { file: "/s/a1.jsonl" }],
    ]);
  });

  it("closes an agent without a session file yet, there being nothing to trash", async () => {
    const fresh = makeAgent({ id: "a1", cwd: CWD, sessionName: "Fresh" });
    const { calls, user } = await renderHeader({
      agent: fresh,
      handler: (call) => (call.method === "DELETE" ? [204, null] : undefined),
    });
    await menu(user);
    await user.click(item("Delete conversation"));
    await user.click(
      within(await screen.findByRole("dialog")).getByRole("button", { name: "Delete" }),
    );
    await waitFor(() =>
      expect(calls.filter((c) => c.method === "DELETE").map((c) => c.url)).toEqual([
        "/api/agents/a1",
      ]),
    );
  });

  it("toasts a failed Delete with the server's message and stays", async () => {
    const error = vi.spyOn(toast, "error").mockImplementation(() => "");
    const { router, user } = await renderHeader({
      handler: (call) =>
        call.method === "DELETE"
          ? [400, { error: { code: "session_not_listed", message: "Kept the file" } }]
          : undefined,
    });
    await menu(user);
    await user.click(item("Delete conversation"));
    await user.click(
      within(await screen.findByRole("dialog")).getByRole("button", { name: "Delete" }),
    );
    await waitFor(() => expect(error).toHaveBeenCalledWith("Kept the file"));
    expect(router.state.location.pathname).toBe("/agents/a1");
    error.mockRestore();
  });
});
