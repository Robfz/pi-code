import type { AgentInfo, RepoLayout, SessionSummary, StreamedSession } from "@pi-code/protocol";
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { toast } from "sonner";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useReviewStore } from "@/features/review/review-state";
import { DESKTOP_QUERY } from "@/lib/use-media-query";
import { createConversationStore } from "@/store/conversation-store";
import { stubMatchMedia } from "@/test/dom-stubs";
import { makeAgent } from "@/test/fixtures";
import { type FetchCall, hydratedStore, renderWithStore, stubFetch } from "@/test/render";
import { ConversationHeader } from "./header";

/** A linked worktree: a plain folder has no tabs. */
const REPO = "/home/me/pi-code";
const CWD = `${REPO}/wt`;
const layout: RepoLayout = { repo: REPO, role: "worktree", main: `${REPO}/main`, worktrees: REPO };

function session(patch: Partial<SessionSummary> & { file: string }): StreamedSession {
  return {
    id: patch.file,
    cwd: CWD,
    layout,
    createdAt: "2026-01-01T00:00:00.000Z",
    updatedAt: "2026-01-01T00:00:00.000Z",
    ...patch,
  };
}

const at = (day: number) => `2026-01-0${day}T00:00:00.000Z`;

/** In creation order: Exited (day 1), Current (day 2), Past session (day 3), Other live (day 4). */
const current = makeAgent({
  id: "a1",
  cwd: CWD,
  layout,
  sessionName: "Current",
  sessionFile: "/s/a1.jsonl",
  startedAt: at(9),
});
const exited = makeAgent({
  id: "a2",
  cwd: CWD,
  layout,
  sessionName: "Exited",
  sessionFile: "/s/a2.jsonl",
  status: "exited",
  startedAt: at(9),
});
const other = makeAgent({
  id: "a4",
  cwd: CWD,
  layout,
  sessionName: "Other live",
  startedAt: at(4),
});
const elsewhere = makeAgent({ id: "a5", cwd: "/home/me/elsewhere", sessionName: "Elsewhere" });
const sessions = [
  session({ file: "/s/a2.jsonl", createdAt: at(1) }),
  session({ file: "/s/a1.jsonl", createdAt: at(2), lastPromptAt: at(8) }),
  session({ file: "/s/past.jsonl", createdAt: at(3), firstMessage: "Past session" }),
];

async function renderHeader({
  agent = current,
  agents = [current, exited, other, elsewhere],
  listed = sessions,
  handler,
}: {
  agent?: AgentInfo;
  agents?: AgentInfo[];
  listed?: StreamedSession[];
  handler?: (call: FetchCall) => [number, unknown] | undefined;
} = {}) {
  const { calls } = stubFetch(handler);
  const store = hydratedStore({ agent });
  const result = await renderWithStore(<ConversationHeader />, store);
  act(() =>
    result.registry.live.setState({
      loaded: true,
      agents: Object.fromEntries(agents.map((a) => [a.id, a])),
      sessions: listed,
    }),
  );
  await result.router.navigate({ to: "/agents/$agentId", params: { agentId: agent.id } });
  return { ...result, store, calls, user: userEvent.setup() };
}

const strip = () => screen.getByRole("navigation", { name: "Conversation tabs" });
const tabs = () => within(strip()).getAllByTestId("conversation-tab");
const tab = (title: string) =>
  tabs().find((t) => within(t).queryByText(title) !== null) as HTMLElement;
/** A tab's link or button. */
const selector = (title: string) => tab(title).firstElementChild as HTMLElement;

beforeEach(() => {
  useReviewStore.setState({ reviews: {} });
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("ConversationHeader tabs", () => {
  beforeEach(() => stubMatchMedia((query) => query === DESKTOP_QUERY));

  it("shows the folder's conversations by creation, the route's agent current", async () => {
    await renderHeader();
    expect(tabs().map((t) => t.textContent)).toEqual([
      "Exited",
      "Current",
      "Past session",
      "Other live",
    ]);
    expect(selector("Current")).toHaveAttribute("aria-current", "page");
    expect(tab("Current")).toHaveClass("bg-sidebar-accent");
    expect(selector("Other live")).not.toHaveAttribute("aria-current");
    // The title stays the page's heading, visually hidden.
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Current");
    expect(screen.getByRole("heading", { level: 1 })).toHaveClass("sr-only");
  });

  it("marks live tabs by status and links them; exited and session tabs are unmarked buttons", async () => {
    await renderHeader({
      agents: [{ ...current, isStreaming: true }, { ...exited, attention: "finished" }, other],
    });
    expect(selector("Current").tagName).toBe("A");
    expect(within(tab("Current")).getByRole("img", { name: "Working" })).toBeInTheDocument();
    expect(selector("Other live")).toHaveAttribute("href", "/agents/a4");
    expect(within(tab("Other live")).getByRole("img", { name: "Idle" })).toBeInTheDocument();
    for (const title of ["Exited", "Past session"]) {
      expect(selector(title).tagName).toBe("BUTTON");
      expect(within(tab(title)).queryByRole("img")).toBeNull();
      expect(selector(title)).toHaveAttribute("title", title);
    }
  });

  it("restarts an exited tab, resumes a session tab, then shows it", async () => {
    let release: () => void = () => {};
    const { calls, router, user } = await renderHeader({
      handler: (call) => {
        if (call.url === "/api/agents/a2/restart") {
          return [200, { agent: { ...exited, status: "starting" } }];
        }
        if (call.url === "/api/agents" && call.method === "POST") {
          return new Promise<[number, unknown]>((resolve) => {
            release = () => resolve([201, { agent: makeAgent({ id: "a9" }) }]);
          }) as never;
        }
        return undefined;
      },
    });
    await user.click(selector("Exited"));
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/a2"));
    expect(calls.some((c) => c.method === "POST" && c.url === "/api/agents/a2/restart")).toBe(true);

    await user.click(selector("Past session"));
    // While the resume runs its tab spins and the others don't open.
    await waitFor(() =>
      expect(within(tab("Past session")).getByRole("img", { name: "Working" })).toBeVisible(),
    );
    expect(selector("Exited")).toBeDisabled();
    release();
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/a9"));
    expect(calls.find((c) => c.url === "/api/agents")?.body).toEqual({
      sessionFile: "/s/past.jsonl",
    });
  });

  it("disables sessions and exited agents in a missing folder, keeping their ×; no +", async () => {
    await renderHeader({
      listed: sessions.map((s) => ({
        ...s,
        missing: true as const,
        layout: { ...layout, missing: true as const },
      })),
    });
    expect(selector("Exited")).toBeDisabled();
    expect(selector("Past session")).toBeDisabled();
    expect(selector("Other live")).toHaveAttribute("href", "/agents/a4");
    expect(
      within(tab("Past session")).getByRole("button", { name: "Delete Past session" }),
    ).toBeEnabled();
    expect(screen.queryByRole("button", { name: /^New conversation in/ })).toBeNull();
  });

  it("× asks Delete {title}?; Cancel keeps it, Delete trashes it and shows the folder", async () => {
    const { calls, router, user } = await renderHeader({
      handler: (call) => (call.method === "DELETE" ? [204, null] : undefined),
    });
    const deletes = () => calls.filter((c) => c.method === "DELETE");
    await user.click(screen.getByRole("button", { name: "Delete Current" }));
    const dialog = await screen.findByRole("dialog", { name: "Delete Current?" });
    expect(dialog).toHaveTextContent("It moves to the Trash, and pi stops if it's running.");
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(deletes()).toEqual([]);

    await user.click(screen.getByRole("button", { name: "Delete Current" }));
    await user.click(
      within(await screen.findByRole("dialog")).getByRole("button", { name: "Delete" }),
    );
    await waitFor(() => expect(router.state.location.pathname).toBe("/folder"));
    expect(router.state.location.search).toEqual({ cwd: CWD });
    expect(deletes().map((c) => [c.url, c.body])).toEqual([
      ["/api/sessions", { file: "/s/a1.jsonl" }],
    ]);
  });

  it("closes an agent without a session file yet, there being nothing to trash, and stays", async () => {
    const { calls, router, user } = await renderHeader({
      handler: (call) => (call.method === "DELETE" ? [204, null] : undefined),
    });
    await user.click(screen.getByRole("button", { name: "Delete Other live" }));
    await user.click(
      within(await screen.findByRole("dialog")).getByRole("button", { name: "Delete" }),
    );
    await waitFor(() =>
      expect(calls.filter((c) => c.method === "DELETE").map((c) => c.url)).toEqual([
        "/api/agents/a4",
      ]),
    );
    // Enabled again once the deletion has run its course.
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "Delete Other live" })).toBeEnabled(),
    );
    expect(router.state.location.pathname).toBe("/agents/a1");
  });

  it("trashes the session file the agent has when Delete is confirmed", async () => {
    const { calls, registry, user } = await renderHeader({
      handler: (call) => (call.method === "DELETE" ? [204, null] : undefined),
    });
    await user.click(screen.getByRole("button", { name: "Delete Current" }));
    const dialog = await screen.findByRole("dialog");
    act(() =>
      registry.live.setState((s) => ({
        agents: { ...s.agents, a1: { ...current, sessionFile: "/s/new.jsonl" } },
      })),
    );
    await user.click(within(dialog).getByRole("button", { name: "Delete" }));
    await waitFor(() =>
      expect(calls.filter((c) => c.method === "DELETE").map((c) => c.body)).toEqual([
        { file: "/s/new.jsonl" },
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
    await user.click(screen.getByRole("button", { name: "Delete Current" }));
    await user.click(
      within(await screen.findByRole("dialog")).getByRole("button", { name: "Delete" }),
    );
    await waitFor(() => expect(error).toHaveBeenCalledWith("Kept the file"));
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "Delete Current" })).toBeEnabled(),
    );
    expect(router.state.location.pathname).toBe("/agents/a1");
    error.mockRestore();
  });

  it("shows × on every tab, hidden with a fine pointer unless current, hovered or focused", async () => {
    await renderHeader();
    for (const t of tabs()) {
      expect(within(t).getByRole("button", { name: /^Delete / })).toBeInTheDocument();
    }
    expect(screen.getByRole("button", { name: "Delete Current" }).className).not.toMatch(
      /opacity-0/,
    );
    expect(screen.getByRole("button", { name: "Delete Exited" })).toHaveClass(
      "pointer-fine:not-group-hover/tab:not-group-has-focus-visible/tab:opacity-0",
    );
  });

  it("starts a new conversation in the folder from +, after the last tab", async () => {
    const { calls, router, user } = await renderHeader({
      handler: (call) =>
        call.url === "/api/agents" && call.method === "POST"
          ? [201, { agent: makeAgent({ id: "a7" }) }]
          : undefined,
    });
    const plus = within(strip()).getByRole("button", { name: "New conversation in pi-code/wt" });
    expect(plus.previousElementSibling).toBe(tab("Other live"));
    await user.click(plus);
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/a7"));
    expect(calls.find((c) => c.url === "/api/agents")?.body).toEqual({ cwd: CWD });
  });

  it("offers no tabs or + before the overview lists the agent", async () => {
    stubFetch();
    // The store's agent before its snapshot: no cwd yet.
    await renderWithStore(<ConversationHeader />, createConversationStore("a1"));
    expect(within(strip()).queryAllByTestId("conversation-tab")).toEqual([]);
    expect(screen.queryByRole("button", { name: /^New conversation in/ })).toBeNull();
  });

  it("offers no + in a container", async () => {
    const legacy = makeAgent({
      id: "a1",
      cwd: REPO,
      sessionName: "Legacy",
      layout: { ...layout, role: "container" },
    });
    await renderHeader({ agent: legacy, agents: [legacy], listed: [] });
    expect(tabs().map((t) => t.textContent)).toEqual(["Legacy"]);
    expect(screen.queryByRole("button", { name: /^New conversation in/ })).toBeNull();
  });

  it("has no tabs in a plain folder, whose conversations the sidebar lists", async () => {
    const plain = makeAgent({ id: "a1", cwd: "/home/me/plain", sessionName: "Plain" });
    const sibling = makeAgent({ id: "a3", cwd: "/home/me/plain", sessionName: "Sibling" });
    await renderHeader({ agent: plain, agents: [plain, sibling], listed: [] });
    expect(screen.queryByRole("navigation", { name: "Conversation tabs" })).toBeNull();
    expect(screen.queryByRole("button", { name: /^New conversation in/ })).toBeNull();
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Plain");
    // The toggle keeps the row's right end.
    const toggle = screen.getByRole("button", { name: "Toggle side pane" });
    expect(toggle.previousElementSibling).toHaveClass("flex-1");
  });

  it("has no menu, Fork, Compact, density, connection or run state", async () => {
    await renderHeader({ agents: [{ ...current, isStreaming: true }] });
    const header = screen.getByRole("banner");
    for (const name of ["More", "Fork", "Compact", "Transcript density"]) {
      expect(within(header).queryByRole("button", { name })).toBeNull();
    }
    expect(within(header).queryByTestId("connection")).toBeNull();
    expect(within(header).queryByTestId("header-run-state")).toBeNull();
    expect(within(header).queryByTestId("breadcrumb-folder")).toBeNull();
  });
});

describe("ConversationHeader side-pane toggle", () => {
  it("toggles the pane on desktop, following it in aria-expanded", async () => {
    stubMatchMedia((query) => query === DESKTOP_QUERY);
    const { user } = await renderHeader();
    const toggle = screen.getByRole("button", { name: "Toggle side pane" });
    expect(toggle).toHaveAttribute("aria-expanded", "false");
    expect(toggle).toHaveAttribute("aria-controls", "review-pane");
    expect(toggle.previousElementSibling).toBe(strip());
    await user.click(toggle);
    expect(useReviewStore.getState().reviews.a1?.paneOpen).toBe(true);
    expect(toggle).toHaveAttribute("aria-expanded", "true");
    await user.click(toggle);
    expect(useReviewStore.getState().reviews.a1?.paneOpen).toBe(false);
    expect(screen.queryByTestId("pane-dirty")).toBeNull();
  });

  it("dots itself while the working tree is dirty", async () => {
    stubMatchMedia((query) => query === DESKTOP_QUERY);
    const { store } = await renderHeader();
    act(() =>
      store.getState().apply({ type: "git_status", status: { branch: "main", dirty: true } }, 1),
    );
    const toggle = await screen.findByRole("button", {
      name: "Toggle side pane, uncommitted changes",
    });
    const dot = within(toggle).getByTestId("pane-dirty");
    // Amber is kept for "needs input".
    expect(dot).toHaveClass("bg-muted-foreground");
    expect(dot).not.toHaveClass("bg-status-input");
  });
});

describe("ConversationHeader on phones", () => {
  beforeEach(() => stubMatchMedia(() => false));

  it("shows × on the current tab only, then + and the side-pane link outside the scroll", async () => {
    await renderHeader();
    expect(screen.getAllByRole("button", { name: /^Delete / })).toHaveLength(1);
    expect(within(tab("Current")).getByRole("button", { name: "Delete Current" })).toBeVisible();
    const plus = screen.getByRole("button", { name: "New conversation in pi-code/wt" });
    const pane = screen.getByRole("link", { name: "Side pane" });
    expect(strip()).not.toContainElement(plus);
    expect(strip().nextElementSibling).toBe(plus);
    expect(plus.nextElementSibling).toBe(pane);
    expect(pane).toHaveAttribute("href", "/agents/a1/diff");
    expect(screen.queryByRole("button", { name: /^Toggle side pane/ })).toBeNull();
  });

  it("keeps × on the tabs that don't open, a missing folder's", async () => {
    await renderHeader({
      listed: sessions.map((s) => ({
        ...s,
        missing: true as const,
        layout: { ...layout, missing: true as const },
      })),
    });
    expect(
      screen.getAllByRole("button", { name: /^Delete / }).map((b) => b.getAttribute("aria-label")),
    ).toEqual(["Delete Exited", "Delete Current", "Delete Past session"]);
  });

  it("starts with Home and the conversations sheet", async () => {
    await renderHeader();
    const header = screen.getByRole("banner");
    expect(within(header).getByRole("link", { name: "Home" })).toHaveAttribute("href", "/");
    expect(within(header).getByRole("button", { name: "Conversations" })).toBeInTheDocument();
  });
});
