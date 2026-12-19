import {
  type AgentInfo,
  initialLiveState,
  type RpcSessionState,
  type SessionStats,
} from "@pi-code/protocol";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ConversationScreen } from "@/features/conversation/conversation-screen";
import { useConversationUi } from "@/features/conversation/conversation-ui";
import { useDrafts } from "@/store/drafts";
import { stubMatchMedia } from "@/test/dom-stubs";
import { makeAgent } from "@/test/fixtures";
import { type FetchCall, hydratedStore, renderWithStore, stubFetch } from "@/test/render";

const baseAgent = makeAgent({ id: "a1", cwd: "/home/me/alpha", sessionName: "Refactor auth" });

const stats: SessionStats = {
  sessionFile: "/s/a1.jsonl",
  sessionId: "s1",
  userMessages: 2,
  assistantMessages: 3,
  toolCalls: 5,
  toolResults: 5,
  totalMessages: 10,
  tokens: { input: 12_000, output: 3_400, cacheRead: 0, cacheWrite: 0, total: 15_400 },
  cost: 0.42,
  contextUsage: { tokens: 84_000, contextWindow: 200_000, percent: 42 },
};

async function renderPhone({
  agent = baseAgent,
  running = false,
  handler,
}: {
  agent?: AgentInfo;
  running?: boolean;
  handler?: (call: FetchCall) => [number, unknown] | undefined;
} = {}) {
  const { calls } = stubFetch(handler);
  const store = hydratedStore({
    agent,
    gitStatus: { branch: "feature/x", dirty: true },
    stats,
    ...(running && { live: { ...initialLiveState(), run: { active: true } } }),
  });
  const result = await renderWithStore(<ConversationScreen />, store);
  act(() => result.registry.live.setState({ loaded: true, agents: { a1: agent }, sessions: [] }));
  await act(() => result.router.navigate({ to: "/agents/$agentId", params: { agentId: "a1" } }));
  return { ...result, calls, store, user: userEvent.setup() };
}

const rpcBodies = (calls: FetchCall[]) =>
  calls.filter((call) => call.url === "/api/agents/a1/rpc").map((call) => call.body);

async function openSheet(user: ReturnType<typeof userEvent.setup>) {
  await user.click(screen.getByRole("button", { name: "Session menu" }));
  return screen.findByTestId("session-sheet");
}

beforeEach(() => {
  stubMatchMedia(() => false);
  useConversationUi.getState().reset();
});
afterEach(() => vi.unstubAllGlobals());

describe("phone conversation header", () => {
  it("shows the title over repo · branch, with no tabs, pane toggle or status bar", async () => {
    await renderPhone();
    const header = screen.getByTestId("phone-header");
    expect(within(header).getByRole("heading", { level: 1 })).toHaveTextContent("Refactor auth");
    expect(header).toHaveTextContent("alpha · feature/x");
    expect(within(header).queryByRole("img", { name: "Working" })).toBeNull();
    expect(screen.queryByRole("navigation", { name: "Conversation tabs" })).toBeNull();
    expect(screen.queryByRole("button", { name: /side pane/i })).toBeNull();
    expect(screen.queryByTestId("status-bar")).toBeNull();
  });

  it("puts the working dots before the subtitle while it runs", async () => {
    await renderPhone({ running: true });
    const header = screen.getByTestId("phone-header");
    expect(within(header).getByRole("img", { name: "Working" })).toBeInTheDocument();
  });
});

describe("session sheet", () => {
  it("states the run, folder and branch, context and cost", async () => {
    const { user } = await renderPhone();
    const sheet = await openSheet(user);
    expect(within(sheet).getByRole("heading", { name: "Refactor auth" })).toBeInTheDocument();
    expect(sheet).toHaveTextContent("Idle");
    expect(sheet).toHaveTextContent("alpha · feature/x");
    expect(within(sheet).getByRole("img", { name: "uncommitted changes" })).toHaveClass(
      "bg-muted-foreground",
    );
    const context = within(sheet).getByRole("button", { name: "Session stats" });
    expect(context).toHaveTextContent("42% of 200k");
    expect(context).toHaveTextContent("$0.420");
    expect(within(context).getByTestId("context-bar").firstElementChild).toHaveClass(
      "bg-muted-foreground",
    );
    expect(within(sheet).queryByRole("button", { name: "Stop run" })).toBeNull();
  });

  it("opens the stats sheet from the context line", async () => {
    const { user, router } = await renderPhone();
    const sheet = await openSheet(user);
    await user.click(within(sheet).getByRole("button", { name: "Session stats" }));
    expect(await screen.findByTestId("stats-sheet")).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByTestId("session-sheet")).toBeNull());
    // One sheet entry on the history, handed from the session sheet to the stats sheet.
    await waitFor(() => expect(router.history.location.state.sheet).toBeDefined());
    expect(router.history.location.state.__TSR_index).toBe(2);
  });

  it("opens the fork, rename and compact sheets", async () => {
    const { user } = await renderPhone();
    for (const [action, sheet] of [
      ["Fork", "fork-sheet"],
      ["Rename", "rename-sheet"],
      ["Compact", "compact-sheet"],
    ] as const) {
      await user.click(within(await openSheet(user)).getByRole("button", { name: action }));
      expect(await screen.findByTestId(sheet)).toBeInTheDocument();
      act(() => useConversationUi.getState().closeSheet());
      await waitFor(() => expect(screen.queryByTestId(sheet)).toBeNull());
    }
  });

  it("stops the run from Stop run, shown while it runs", async () => {
    const { user, calls } = await renderPhone({ running: true });
    const sheet = await openSheet(user);
    expect(sheet).toHaveTextContent("Working");
    await user.click(within(sheet).getByRole("button", { name: "Stop run" }));
    await waitFor(() => expect(rpcBodies(calls)).toEqual([{ type: "abort" }]));
  });

  it("states Needs input over a running run, as the desktop header does", async () => {
    const { user } = await renderPhone({
      agent: { ...baseAgent, attention: "input" },
      running: true,
    });
    const sheet = await openSheet(user);
    expect(sheet).toHaveTextContent("Needs input");
    expect(sheet).not.toHaveTextContent("Working");
    expect(sheet.querySelector('[data-slot="working-dots"]')).toBeNull();
  });

  it("asks before deleting the conversation", async () => {
    const { user } = await renderPhone();
    await user.click(
      within(await openSheet(user)).getByRole("button", { name: "Delete conversation" }),
    );
    expect(
      await screen.findByRole("dialog", { name: "Delete Refactor auth?" }),
    ).toBeInTheDocument();
  });

  it("reddens the context meter from 80%, and says when the context is unknown", async () => {
    const { user, store } = await renderPhone();
    act(() =>
      store.setState({
        stats: { ...stats, contextUsage: { tokens: 170_000, contextWindow: 200_000, percent: 85 } },
      }),
    );
    let context = within(await openSheet(user)).getByRole("button", { name: "Session stats" });
    expect(context).toHaveTextContent("85% of 200k");
    expect(within(context).getByTestId("context-bar").firstElementChild).toHaveClass(
      "bg-status-error",
    );
    const { contextUsage: _, ...unknown } = stats;
    act(() => store.setState({ stats: unknown }));
    context = within(screen.getByTestId("session-sheet")).getByRole("button", {
      name: "Session stats",
    });
    expect(context).toHaveTextContent("Context unknown");
    expect(within(context).queryByTestId("context-bar")).toBeNull();
  });

  it("states how long the run has been going", async () => {
    const { user, store } = await renderPhone({ running: true });
    act(() =>
      store.setState((s) => ({
        live: { ...s.live, run: { ...s.live.run, startedAt: Date.now() - 75_000 } },
      })),
    );
    // At least 75s by the time the sheet shows it; rounded, later on a slow run.
    expect(await openSheet(user)).toHaveTextContent(/Working·1m 1[5-9]s/);
  });

  it("goes to the session tree and Settings in the sheet's history entry", async () => {
    for (const [action, path] of [
      ["Session tree", "/agents/a1/tree"],
      ["Settings", "/settings"],
    ] as const) {
      const { user, router, unmount } = await renderPhone();
      await user.click(within(await openSheet(user)).getByRole("button", { name: action }));
      await waitFor(() => expect(router.state.location.pathname).toBe(path));
      expect(router.history.location.state.__TSR_index).toBe(2);
      act(() => router.history.back());
      await waitFor(() => expect(router.state.location.pathname).toBe("/agents/a1"));
      expect(router.history.location.state.sheet).toBeUndefined();
      unmount();
    }
  });

  it("forks in place, leaving no entry of the sheets' behind", async () => {
    const { user, router } = await renderPhone({
      handler: (call) => {
        const type = (call.body as { type?: string } | undefined)?.type;
        if (type === "get_fork_messages") {
          return [200, { data: { messages: [{ entryId: "u1", text: "first ask" }] } }];
        }
        if (type === "fork") return [200, { data: { cancelled: false, text: "first ask" } }];
        return undefined;
      },
    });
    await user.click(within(await openSheet(user)).getByRole("button", { name: "Fork" }));
    const fork = await screen.findByTestId("fork-sheet");
    await user.click(await within(fork).findByRole("button", { name: "first ask" }));
    await waitFor(() => expect(screen.queryByTestId("fork-sheet")).toBeNull());
    await waitFor(() => expect(router.history.location.state.sheet).toBeUndefined());
    expect(router.state.location.pathname).toBe("/agents/a1");
    expect(router.history.location.state.__TSR_index).toBe(1);
  });

  it("leaves the deleted conversation's entry for its folder, so back skips it", async () => {
    const { user, router } = await renderPhone();
    await user.click(
      within(await openSheet(user)).getByRole("button", { name: "Delete conversation" }),
    );
    const dialog = await screen.findByRole("dialog", { name: "Delete Refactor auth?" });
    await user.click(within(dialog).getByRole("button", { name: "Delete" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/folder"));
    expect(router.history.location.state.__TSR_index).toBe(1);
    act(() => router.history.back());
    await waitFor(() => expect(router.state.location.pathname).toBe("/"));
  });

  it("starts a new conversation in the conversation's folder", async () => {
    const { user, calls, router } = await renderPhone({
      handler: (call) =>
        call.url === "/api/agents" && call.method === "POST"
          ? [201, { agent: makeAgent({ id: "a2", cwd: "/home/me/alpha" }) }]
          : undefined,
    });
    await user.click(
      within(await openSheet(user)).getByRole("button", {
        name: "New conversation in this folder",
      }),
    );
    await waitFor(() =>
      expect(calls.find((call) => call.method === "POST")?.body).toEqual({
        cwd: "/home/me/alpha",
      }),
    );
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/a2"));
    // The sheet's entry gave way: the new conversation sits right on top of this one.
    expect(router.history.location.state.__TSR_index).toBe(2);
    act(() => router.history.back());
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/a1"));
    expect(router.history.location.state.sheet).toBeUndefined();
    expect(router.history.location.state.__TSR_index).toBe(1);
  });
});

describe("composer dock", () => {
  it("rests as a pill, turns into the card while focused or holding a draft", async () => {
    await renderPhone();
    const composer = screen.getByTestId("composer");
    const box = screen.getByRole("textbox", { name: "Message" });
    expect(composer).toHaveAttribute("data-variant", "pill");
    fireEvent.focus(box);
    expect(composer).toHaveAttribute("data-variant", "card");
    fireEvent.blur(box, { relatedTarget: screen.getByRole("button", { name: "Session menu" }) });
    expect(composer).toHaveAttribute("data-variant", "pill");
    act(() => useDrafts.getState().replace("a1", "half a thought"));
    expect(composer).toHaveAttribute("data-variant", "card");
  });

  it("keeps the card's buttons under a tap that takes no focus, collapsing after its click", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      await renderPhone();
      const composer = screen.getByTestId("composer");
      const box = screen.getByRole("textbox", { name: "Message" });
      fireEvent.focus(box);
      // WebKit: tapping a button blurs the textarea without focusing the button.
      fireEvent.blur(box, { relatedTarget: null });
      expect(composer).toHaveAttribute("data-variant", "card");
      fireEvent.click(screen.getByTitle("Model and thinking"));
      expect(useConversationUi.getState().sheet).toEqual({ agentId: "a1", kind: "model" });
      act(() => vi.runOnlyPendingTimers());
      expect(composer).toHaveAttribute("data-variant", "pill");
    } finally {
      vi.useRealTimers();
    }
  });

  it("stays the card while focus moves within the dock", async () => {
    await renderPhone();
    const composer = screen.getByTestId("composer");
    const box = screen.getByRole("textbox", { name: "Message" });
    fireEvent.focus(box);
    const chip = screen.getByTitle("Model and thinking");
    fireEvent.blur(box, { relatedTarget: chip });
    fireEvent.focus(chip);
    expect(composer).toHaveAttribute("data-variant", "card");
    expect(screen.getByTitle("Model and thinking")).toBe(chip);
    fireEvent.blur(chip, { relatedTarget: screen.getByRole("button", { name: "Session menu" }) });
    expect(composer).toHaveAttribute("data-variant", "pill");
  });

  it("shows the card while the draft holds attachments only", async () => {
    await renderPhone();
    expect(screen.getByTestId("composer")).toHaveAttribute("data-variant", "pill");
    act(() =>
      useDrafts
        .getState()
        .setAttachments("a1", [{ key: "f1", name: "notes.txt", kind: "text", text: "hi" }]),
    );
    expect(screen.getByTestId("composer")).toHaveAttribute("data-variant", "card");
    expect(screen.getByText("notes.txt")).toBeInTheDocument();
  });

  it("sets the measured dock's height on the column, which the transcript pads by", async () => {
    let resize: () => void = () => {};
    vi.stubGlobal(
      "ResizeObserver",
      class {
        constructor(callback: () => void) {
          resize = callback;
        }
        observe() {}
        disconnect() {}
      },
    );
    await renderPhone();
    const column = screen.getByTestId("conversation-column");
    expect(column).toHaveClass("dock-space");
    expect(screen.getByTestId("transcript-column")).toHaveClass("pb-(--dock-space)");
    Object.defineProperty(screen.getByTestId("composer-column"), "offsetHeight", {
      configurable: true,
      get: () => 140,
    });
    act(() => resize());
    expect(column.style.getPropertyValue("--dock-h")).toBe("140px");
  });

  it("shows the card, with its model chip, while pi reports no model", async () => {
    const { store } = await renderPhone();
    expect(screen.getByTestId("composer")).toHaveAttribute("data-variant", "pill");
    act(() => store.setState({ state: { thinkingLevel: "off" } as RpcSessionState }));
    expect(screen.getByTestId("composer")).toHaveAttribute("data-variant", "card");
    expect(screen.getByTitle("Model and thinking")).toHaveTextContent("Select model");
  });

  it("shows queued messages as a chip above the composer", async () => {
    const { store } = await renderPhone({ running: true });
    act(() =>
      store.setState((s) => ({
        live: {
          ...s.live,
          queue: { steering: [], followUp: ["Also update the tests", "And docs"] },
        },
      })),
    );
    const chip = screen.getByTestId("queue");
    expect(chip).toHaveTextContent("Queued · Also update the tests");
    expect(chip).toHaveTextContent("+1");
    expect(within(chip).getByRole("button", { name: "Stop & edit" })).toBeInTheDocument();
    expect(chip.compareDocumentPosition(screen.getByTestId("composer"))).toBe(
      Node.DOCUMENT_POSITION_FOLLOWING,
    );
  });
});
