import {
  type AgentInfo,
  applySidebarPatch,
  type PrAttachments,
  type RepoLayout,
  type SessionSummary,
  type SidebarPatch,
  type SidebarView,
} from "@pi-code/protocol";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
} from "@tanstack/react-router";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "@/App";
import { DeleteConversationProvider } from "@/features/sessions/delete-conversation";
import { WorktreeActionsProvider } from "@/features/worktrees/worktree-actions";
import { createQueryClient } from "@/lib/query-client";
import { DESKTOP_QUERY } from "@/lib/use-media-query";
import { RELATIVE_TIME_TICK_MS } from "@/lib/use-now";
import { createAppRouter } from "@/router";
import { stubMatchMedia } from "@/test/dom-stubs";
import { FakeEventSource, sendFrame } from "@/test/fake-event-source";
import { makeAgent, makePr, makeSnapshot } from "@/test/fixtures";
import { type FetchCall, stubFetch } from "@/test/render";
import { Sidebar } from "./sidebar";

function session(patch: Partial<SessionSummary> & { file: string }): SessionSummary {
  return {
    id: patch.file,
    cwd: "/home/me/project",
    createdAt: "2026-01-01T00:00:00.000Z",
    updatedAt: "2026-01-01T00:00:00.000Z",
    ...patch,
  };
}

const recent = (minutesAgo: number) => new Date(Date.now() - minutesAgo * 60_000).toISOString();

/** The server's sidebar state, as `PATCH /api/sidebar` leaves it (every path exists). */
let serverSidebar: SidebarView = { pinned: [], collapsed: [], mains: {} };

async function renderSidebar(
  path = "/",
  handler: (call: FetchCall) => [number, unknown] | undefined = () => undefined,
) {
  stubMatchMedia((query) => query === DESKTOP_QUERY);
  const fetchStub = stubFetch((call) => {
    const answer = handler(call);
    if (answer) return answer;
    if (call.url === "/api/sidebar" && call.method === "PATCH") {
      serverSidebar = applySidebarPatch(serverSidebar, call.body as SidebarPatch);
      return [200, { sidebar: serverSidebar }];
    }
    const match = /^\/api\/agents\/([^/]+)\/snapshot$/.exec(call.url);
    if (match) return [200, makeSnapshot({ agent: makeAgent({ id: match[1] }) })];
    if (call.url === "/api/sessions") return [200, { sessions: [] }];
    return undefined;
  });
  const router = createAppRouter({ history: createMemoryHistory({ initialEntries: [path] }) });
  render(<App router={router} queryClient={createQueryClient()} />);
  await screen.findByRole("navigation", { name: "Conversations" });
  return { router, ...fetchStub };
}

function baseline(
  agents: AgentInfo[],
  sessions: SessionSummary[] = [],
  branches: Record<string, string> = {},
  state: Partial<SidebarView> = {},
  prs: PrAttachments = {},
) {
  const sidebar = { pinned: [], collapsed: [], mains: {}, ...state };
  serverSidebar = sidebar;
  sendFrame({ type: "baseline", agents, sessions, branches, sidebar, prs });
}

/**
 * Hold the `fetch` calls `matches` picks until their release function (in call order) runs;
 * the others go through to the current stub.
 */
function holdFetch(
  matches: (input: RequestInfo | URL, init?: RequestInit) => boolean,
): Array<() => void> {
  const held: Array<() => void> = [];
  const stub = globalThis.fetch;
  vi.stubGlobal("fetch", (input: RequestInfo | URL, init?: RequestInit) =>
    matches(input, init)
      ? new Promise<Response>((resolve) => held.push(() => resolve(stub(input, init))))
      : stub(input, init),
  );
  return held;
}

const nav = () => screen.getByRole("navigation", { name: "Conversations" });
const active = () => within(nav()).getByRole("group", { name: "Active" });
const tree = () => within(nav()).getByRole("list", { name: "Folders" });
/** The tree's row labelled `label` (a repo header's own row included). */
const folder = (label: string) => {
  const found = within(tree())
    .getAllByTestId("sidebar-folder")
    .find((row) => within(row).getAllByTestId("sidebar-folder-label")[0]?.textContent === label);
  if (!found) throw new Error(`no folder row ${label}`);
  return found;
};
/** A row's select button (or, on a collapsible header whose title toggles, its toggle). */
const open = (label: string) => folder(label).querySelector("button") as HTMLButtonElement;
/** The tree's group (a repo or a plain folder) whose header is labelled `label`. */
const group = (label: string) =>
  folder(label).closest('[data-testid="sidebar-group"]') as HTMLElement;
/** The conversation rows under the plain folder labelled `label`. */
const rows = (label: string) => within(group(label)).queryAllByTestId("sidebar-row");
const titleOf = (row: HTMLElement) => within(row).getByTestId("sidebar-row-title").textContent;
const titles = (label: string) => rows(label).map(titleOf);
/** The row titled `title` under the plain folder `label`. */
const row = (label: string, title: string) => {
  const found = rows(label).find((r) => titleOf(r) === title);
  if (!found) throw new Error(`no row ${title} under ${label}`);
  return found;
};
/** A row's link or button. */
const opener = (label: string, title: string) => row(label, title).firstElementChild as HTMLElement;
const labels = () =>
  within(tree())
    .queryAllByTestId("sidebar-folder-label")
    .map((label) => label.textContent);
const marks = (label: string) =>
  within(open(label))
    .queryAllByRole("img")
    .map((mark) => mark.getAttribute("aria-label"));
const patches = (calls: FetchCall[]) =>
  calls.filter((c) => c.url === "/api/sidebar" && c.method === "PATCH").map((c) => c.body);

afterEach(() => vi.unstubAllGlobals());

const R = "/home/me/Dev/pi-code";
const layout = (role: RepoLayout["role"], missing = false): RepoLayout => ({
  repo: R,
  role,
  main: `${R}/main`,
  worktrees: R,
  ...(missing ? { missing: true as const } : {}),
});

describe("Sidebar tree", () => {
  it("lists a plain folder's conversations under it, live agents also under Active", async () => {
    await renderSidebar();
    baseline(
      [
        makeAgent({
          id: "a1",
          cwd: "/home/me/pi-code",
          sessionName: "Desktop design doc",
          sessionFile: "f1",
        }),
        makeAgent({ id: "a2", cwd: "/home/me/Kepi/phoenix", sessionName: "Phoenix" }),
      ],
      [
        session({ file: "f1", cwd: "/home/me/pi-code", lastPromptAt: recent(3) }),
        session({ file: "f2", cwd: "/home/me/pi-code", name: "Refactor catalog" }),
        session({
          file: "f3",
          cwd: "/home/me/phoenix/phoenix",
          firstMessage: "Old phoenix",
          lastPromptAt: recent(60),
        }),
      ],
      { "/home/me/pi-code": "main", "/home/me/phoenix/phoenix": "stale" },
      {},
      { f1: [makePr({ number: 42 })] },
    );
    await within(nav()).findByText("Refactor catalog");
    expect(labels()).toEqual(["pi-code", "phoenix/phoenix", "Kepi/phoenix"]);
    // Each folder's conversations in row order (the latest-active first).
    expect(titles("pi-code")).toEqual(["Desktop design doc", "Refactor catalog"]);
    expect(titles("phoenix/phoenix")).toEqual(["Old phoenix"]);
    expect(titles("Kepi/phoenix")).toEqual(["Phoenix"]);
    // The branch shows only beside a folder with a live agent.
    expect(within(folder("pi-code")).getByText("main")).toBeInTheDocument();
    expect(within(tree()).queryByText("stale")).toBeNull();
    expect(within(folder("pi-code")).getByText("pi-code")).toHaveAttribute(
      "title",
      "/home/me/pi-code",
    );

    // A tree row: mark, title and last prompt; no PR chip, no folder label. A live agent's links.
    const design = row("pi-code", "Desktop design doc");
    expect(opener("pi-code", "Desktop design doc")).toHaveAttribute("href", "/agents/a1");
    expect(design).not.toHaveTextContent("#42");
    expect(within(design).queryByText("pi-code")).toBeNull();
    expect(within(design).getByText("3m ago")).toBeInTheDocument();
    expect(within(design).getByRole("img", { name: "Idle" })).toBeInTheDocument();
    expect(opener("pi-code", "Refactor catalog").tagName).toBe("BUTTON");
    expect(within(row("pi-code", "Refactor catalog")).queryByRole("img")).toBeNull();

    // Active: mark, title, folder label and last prompt; no PR chip, no ×.
    const activeRow = within(active()).getByRole("link", { name: /Desktop design doc/ });
    expect(activeRow).toHaveAttribute("href", "/agents/a1");
    expect(activeRow).not.toHaveTextContent("#42");
    expect(within(activeRow).getByText("pi-code")).toBeInTheDocument();
    expect(within(activeRow).getByText("3m ago")).toBeInTheDocument();
    expect(within(activeRow).getByRole("img", { name: "Idle" })).toBeInTheDocument();
    expect(within(active()).queryAllByRole("button")).toEqual([]);
  });

  it("has no search or New conversation; a plain folder has + and a × on each row", async () => {
    await renderSidebar();
    baseline(
      [makeAgent({ id: "a1", sessionName: "Running" })],
      [session({ file: "f", name: "Past", lastPromptAt: recent(1) })],
    );
    await waitFor(() => expect(titles("project")).toEqual(["Past", "Running"]));
    expect(within(nav()).queryByRole("searchbox")).toBeNull();
    expect(within(nav()).queryByRole("button", { name: "New conversation" })).toBeNull();
    expect(
      within(folder("project")).getByRole("button", { name: "New conversation in project" }),
    ).toBeEnabled();
    expect(
      within(group("project"))
        .getAllByRole("button", { name: /^Delete/ })
        .map((button) => button.getAttribute("aria-label")),
    ).toEqual(["Delete Past (project)", "Delete Running (project)"]);
    // With a fine pointer the × shows on the current, hovered or focused row only.
    expect(within(row("project", "Past")).getByRole("button", { name: /^Delete/ })).toHaveClass(
      "pointer-fine:not-group-hover/row:not-group-has-focus-visible/row:opacity-0",
    );
    expect(within(active()).queryAllByRole("button")).toEqual([]);
  });

  it("shows Loading… until the baseline, then No conversations yet. without groups", async () => {
    await renderSidebar();
    expect(within(nav()).getByText("Loading…")).toBeInTheDocument();
    baseline([]);
    expect(await within(nav()).findByText("No conversations yet.")).toBeInTheDocument();
  });

  it("marks a collapsed folder with its conversations' Working and most urgent status", async () => {
    await renderSidebar();
    baseline(
      [
        makeAgent({ id: "w", cwd: "/home/me/alpha", isStreaming: true }),
        makeAgent({ id: "f", cwd: "/home/me/alpha", attention: "failed" }),
        makeAgent({ id: "i", cwd: "/home/me/alpha", attention: "input" }),
        makeAgent({ id: "d", cwd: "/home/me/beta", attention: "finished" }),
        makeAgent({ id: "x", cwd: "/home/me/gamma", status: "exited" }),
      ],
      [],
      {},
      { collapsed: ["/home/me/alpha", "/home/me/beta", "/home/me/gamma"] },
    );
    await waitFor(() => expect(labels()).toHaveLength(3));
    expect(marks("alpha")).toEqual(["Working", "Needs input"]);
    expect(marks("beta")).toEqual(["Finished"]);
    expect(marks("gamma")).toEqual([]);
    expect(rows("alpha")).toEqual([]);
  });

  it("refreshes the rows' times every minute", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      await renderSidebar();
      baseline(
        [makeAgent({ id: "a1", sessionName: "Running", sessionFile: "f" })],
        [session({ file: "f", lastPromptAt: recent(1) })],
      );
      expect(await within(active()).findByText("1m ago")).toBeInTheDocument();
      expect(within(row("project", "Running")).getByText("1m ago")).toBeInTheDocument();
      act(() => vi.advanceTimersByTime(RELATIVE_TIME_TICK_MS));
      expect(await within(active()).findByText("2m ago")).toBeInTheDocument();
      expect(within(row("project", "Running")).getByText("2m ago")).toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("Sidebar plain folders", () => {
  it("open a live conversation from its row", async () => {
    const { router } = await renderSidebar();
    baseline([
      makeAgent({ id: "one", sessionName: "One" }),
      makeAgent({ id: "two", sessionName: "Two" }),
    ]);
    await userEvent.setup().click(await waitFor(() => opener("project", "Two")));
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/two"));
  });

  it("restart an exited agent from its row, spinning it and disabling rows meanwhile", async () => {
    const { router, calls } = await renderSidebar("/", (call) =>
      call.url === "/api/agents/x/restart"
        ? [200, { agent: makeAgent({ id: "x", status: "starting" }) }]
        : undefined,
    );
    baseline([
      makeAgent({ id: "x", sessionName: "Exited", status: "exited" }),
      makeAgent({ id: "other", cwd: "/home/me/other", sessionName: "Other", status: "exited" }),
    ]);
    const held = holdFetch((input) => String(input).includes("/restart"));
    const user = userEvent.setup();
    await user.click(await waitFor(() => opener("project", "Exited")));
    await waitFor(() =>
      expect(within(row("project", "Exited")).getByRole("img", { name: "Working" })).toBeVisible(),
    );
    expect(opener("other", "Other")).toBeDisabled();
    expect(
      within(folder("other")).getByRole("button", { name: /^New conversation/ }),
    ).toBeDisabled();
    held[0]?.();
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/x"));
    expect(calls.some((c) => c.url === "/api/agents/x/restart" && c.method === "POST")).toBe(true);
  });

  it("resume a past session from its row, then show it", async () => {
    const { router, calls } = await renderSidebar("/", (call) =>
      call.url === "/api/agents" && call.method === "POST"
        ? [201, { agent: makeAgent({ id: "r1", status: "starting" }) }]
        : undefined,
    );
    baseline([], [session({ file: "/s/past.jsonl", name: "Past", lastPromptAt: recent(5) })]);
    await userEvent.setup().click(await waitFor(() => opener("project", "Past")));
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/r1"));
    expect(calls.find((c) => c.url === "/api/agents")?.body).toEqual({
      sessionFile: "/s/past.jsonl",
    });
  });

  it("toast a failed restart and stay put", async () => {
    const { router } = await renderSidebar("/", (call) =>
      call.url === "/api/agents/x/restart"
        ? [409, { error: { code: "session_owned", message: "session is open elsewhere" } }]
        : undefined,
    );
    baseline([makeAgent({ id: "x", sessionName: "Exited", status: "exited" })]);
    await userEvent.setup().click(await waitFor(() => opener("project", "Exited")));
    expect(await screen.findByText("session is open elsewhere")).toBeInTheDocument();
    expect(router.state.location.pathname).toBe("/");
  });

  it("start a conversation from +, then show it", async () => {
    const { router, calls } = await renderSidebar("/", (call) =>
      call.url === "/api/agents" && call.method === "POST"
        ? [201, { agent: makeAgent({ id: "n1", status: "starting" }) }]
        : undefined,
    );
    baseline([], [session({ file: "/s/past.jsonl", name: "Past" })]);
    const held = holdFetch(
      (input, init) => new URL(String(input)).pathname === "/api/agents" && init?.method === "POST",
    );
    const user = userEvent.setup();
    const plus = await waitFor(() =>
      within(folder("project")).getByRole("button", { name: "New conversation in project" }),
    );
    await user.click(plus);
    await waitFor(() => expect(plus).toBeDisabled());
    expect(opener("project", "Past")).toBeDisabled();
    held[0]?.();
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/n1"));
    expect(calls.find((c) => c.url === "/api/agents")?.body).toEqual({ cwd: "/home/me/project" });
  });

  it("collapse from the header, stored on the server, showing hidden marks meanwhile", async () => {
    const { calls } = await renderSidebar();
    baseline([makeAgent({ id: "w", sessionName: "Busy", isStreaming: true })]);
    const user = userEvent.setup();
    await waitFor(() => expect(titles("project")).toEqual(["Busy"]));
    expect(open("project")).toHaveAttribute("aria-expanded", "true");
    // Expanded, the rows carry their own marks.
    expect(marks("project")).toEqual([]);
    await user.click(open("project"));
    await waitFor(() => expect(rows("project")).toEqual([]));
    expect(patches(calls)).toEqual([{ collapsed: { "/home/me/project": true } }]);
    expect(marks("project")).toEqual(["Working"]);
    await user.click(open("project"));
    await waitFor(() => expect(titles("project")).toEqual(["Busy"]));
    expect(patches(calls).at(-1)).toEqual({ collapsed: { "/home/me/project": false } });
  });

  it("delete a row's conversation after confirming", async () => {
    const { calls } = await renderSidebar("/", (call) =>
      call.method === "DELETE" ? [204, null] : undefined,
    );
    baseline([], [session({ file: "/s/past.jsonl", name: "Past" })]);
    const user = userEvent.setup();
    await user.click(await within(nav()).findByRole("button", { name: "Delete Past (project)" }));
    const dialog = await screen.findByRole("dialog", { name: "Delete Past?" });
    await user.click(within(dialog).getByRole("button", { name: "Delete" }));
    await waitFor(() =>
      expect(calls.filter((c) => c.method === "DELETE").map((c) => [c.url, c.body])).toEqual([
        ["/api/sessions", { file: "/s/past.jsonl" }],
      ]),
    );
  });

  it("in a missing folder: no toggle or +, only live rows open, every row deletes", async () => {
    await renderSidebar();
    const gone = "/home/me/gone";
    baseline(
      [makeAgent({ id: "live", cwd: gone, sessionName: "Live", sessionFile: "gl" })],
      [
        session({ file: "gl", cwd: gone, lastPromptAt: recent(1), missing: true }),
        session({ file: "gp", cwd: gone, name: "Past", missing: true }),
      ],
    );
    await waitFor(() => expect(titles("gone")).toEqual(["Live", "Past"]));
    expect(within(folder("gone")).getByText("missing")).toBeVisible();
    expect(within(folder("gone")).queryAllByRole("button")).toEqual([]);
    expect(opener("gone", "Live")).toHaveAttribute("href", "/agents/live");
    expect(opener("gone", "Past")).toBeDisabled();
    expect(
      within(row("gone", "Past")).getByRole("button", { name: "Delete Past (gone)" }),
    ).toBeEnabled();
  });

  it("highlight the open conversation's row, and a collapsed folder's header holding it", async () => {
    await renderSidebar("/agents/a1");
    baseline([
      makeAgent({ id: "a1", cwd: "/home/me/alpha", sessionName: "A one" }),
      makeAgent({ id: "a2", cwd: "/home/me/alpha", sessionName: "A two" }),
      makeAgent({ id: "b1", cwd: "/home/me/beta", sessionName: "B one" }),
    ]);
    await waitFor(() => expect(opener("alpha", "A one")).toHaveAttribute("aria-current", "page"));
    expect(row("alpha", "A one")).toHaveClass("bg-sidebar-accent");
    expect(opener("alpha", "A two")).not.toHaveAttribute("aria-current");
    expect(opener("beta", "B one")).not.toHaveAttribute("aria-current");
    expect(open("alpha")).not.toHaveAttribute("aria-current");
    await userEvent.setup().click(open("alpha"));
    await waitFor(() => expect(open("alpha")).toHaveAttribute("aria-current", "page"));
    expect(open("beta")).not.toHaveAttribute("aria-current");
  });

  it("uncollapse the folder of the conversation it opens", async () => {
    const { calls } = await renderSidebar("/agents/a1");
    baseline(
      [makeAgent({ id: "a1", sessionName: "Open" })],
      [],
      {},
      {
        collapsed: ["/home/me/project"],
      },
    );
    await waitFor(() => expect(titles("project")).toEqual(["Open"]));
    expect(patches(calls)).toEqual([{ collapsed: { "/home/me/project": false } }]);
  });
});

describe("Sidebar selection", () => {
  it("starts a conversation in a folder without any, then shows it", async () => {
    const { router, calls } = await renderSidebar("/", (call) =>
      call.url === "/api/agents" && call.method === "POST"
        ? [201, { agent: makeAgent({ id: "n1", cwd: `${R}/main`, status: "starting" }) }]
        : undefined,
    );
    // A pinned repo with no conversations: one row for its main checkout.
    baseline([], [], {}, { pinned: [R], mains: { [R]: `${R}/main` } });
    await userEvent.setup().click(await waitFor(() => open("pi-code")));
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/n1"));
    expect(calls.find((c) => c.url === "/api/agents")?.body).toEqual({ cwd: `${R}/main` });
  });
  it("in a missing folder opens only a live latest-active conversation, else /folder", async () => {
    const { router, calls } = await renderSidebar();
    baseline(
      [
        makeAgent({
          id: "live",
          cwd: `${R}/gone-live`,
          sessionFile: "gl",
          layout: layout("worktree"),
        }),
      ],
      [
        session({
          file: "gl",
          cwd: `${R}/gone-live`,
          lastPromptAt: recent(1),
          layout: layout("worktree", true),
        }),
        session({
          file: "gs",
          cwd: `${R}/gone-past`,
          lastPromptAt: recent(1),
          layout: layout("worktree", true),
        }),
      ],
    );
    const user = userEvent.setup();
    await user.click(await waitFor(() => open("gone-live")));
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/live"));
    await user.click(open("gone-past"));
    await waitFor(() => expect(router.state.location.pathname).toBe("/folder"));
    expect(router.state.location.search).toEqual({ cwd: `${R}/gone-past` });
    expect(screen.getByText("This folder is gone from disk.")).toBeInTheDocument();
    expect(calls.filter((c) => c.method === "POST" && !c.url.endsWith("/ack"))).toEqual([]);
  });

  it("opens a checkout's latest-active conversation, restarting it; rows off meanwhile", async () => {
    const { router } = await renderSidebar("/", (call) =>
      call.url === "/api/agents/x/restart"
        ? [200, { agent: makeAgent({ id: "x", cwd: `${R}/wt`, status: "starting" }) }]
        : undefined,
    );
    baseline([
      makeAgent({ id: "x", cwd: `${R}/wt`, status: "exited", layout: layout("worktree") }),
      makeAgent({ id: "m", cwd: `${R}/main`, status: "exited", layout: layout("main") }),
    ]);
    const held = holdFetch((input) => String(input).includes("/restart"));
    const user = userEvent.setup();
    await user.click(await waitFor(() => open("wt")));
    await waitFor(() => expect(marks("wt")).toEqual(["Working"]));
    expect(open("main")).toBeDisabled();
    held[0]?.();
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/x"));
  });

  it("highlights the current folder; selecting it changes nothing", async () => {
    const { router, calls } = await renderSidebar("/agents/a1");
    baseline([
      makeAgent({ id: "a1", cwd: `${R}/alpha`, layout: layout("worktree") }),
      makeAgent({ id: "b1", cwd: `${R}/beta`, layout: layout("worktree") }),
      makeAgent({ id: "a2", cwd: `${R}/alpha`, layout: layout("worktree"), startedAt: recent(0) }),
    ]);
    await waitFor(() => expect(open("alpha")).toHaveAttribute("aria-current", "page"));
    expect(folder("alpha")).toHaveClass("bg-sidebar-accent");
    expect(open("beta")).not.toHaveAttribute("aria-current");
    // a2 is alpha's latest-active conversation, but alpha is already on screen.
    await userEvent.setup().click(open("alpha"));
    expect(router.state.location.pathname).toBe("/agents/a1");
    expect(calls.filter((c) => c.method === "POST" && !c.url.endsWith("/ack"))).toEqual([]);
  });

  it("closes the sheet through onSelect on a row, +, an Active row and Settings", async () => {
    stubFetch((call) => {
      if (call.url === "/api/sessions") return [200, { sessions: [] }];
      if (call.url === "/api/agents" && call.method === "POST") {
        return [201, { agent: makeAgent({ id: "n1", status: "starting" }) }];
      }
      return undefined;
    });
    const onSelect = vi.fn();
    const rootRoute = createRootRoute({
      component: () => (
        <WorktreeActionsProvider>
          <DeleteConversationProvider>
            <Sidebar onSelect={onSelect} />
          </DeleteConversationProvider>
        </WorktreeActionsProvider>
      ),
    });
    const router = createRouter({
      routeTree: rootRoute.addChildren([
        createRoute({ getParentRoute: () => rootRoute, path: "$", component: () => null }),
      ]),
      history: createMemoryHistory({ initialEntries: ["/"] }),
    });
    render(<App router={router as never} queryClient={createQueryClient()} />);
    await screen.findByRole("navigation", { name: "Conversations" });
    baseline([makeAgent({ id: "a1", sessionName: "Running" })]);
    const user = userEvent.setup();
    await user.click(await within(active()).findByRole("link", { name: /Running/ }));
    await user.click(opener("project", "Running"));
    await user.click(within(nav()).getByRole("button", { name: "New conversation in project" }));
    await user.click(within(nav()).getByRole("link", { name: "Settings" }));
    expect(onSelect).toHaveBeenCalledTimes(4);
  });
});

describe("Sidebar with layout repos", () => {
  /** A repo with a container conversation, a main checkout, two linked worktrees (one missing). */
  function layoutBaseline(sidebar?: Partial<SidebarView>, { legacy = true } = {}) {
    baseline(
      [
        makeAgent({
          id: "main-agent",
          cwd: `${R}/main`,
          sessionName: "Release checklist",
          sessionFile: "mf",
          layout: layout("main"),
        }),
        makeAgent({
          id: "wt-agent",
          cwd: `${R}/worktree-support`,
          sessionName: "Design worktrees",
          isStreaming: true,
          layout: layout("worktree"),
        }),
      ],
      [
        session({ file: "mf", cwd: `${R}/main`, lastPromptAt: recent(5), layout: layout("main") }),
        ...(legacy
          ? [
              session({
                file: "c1",
                cwd: R,
                name: "Notes on the layout",
                lastPromptAt: recent(60),
                layout: layout("container"),
              }),
            ]
          : []),
        session({
          file: "m1",
          cwd: `${R}/old-spike`,
          name: "Try the thing",
          lastPromptAt: recent(60 * 24),
          layout: layout("worktree", true),
        }),
        session({ file: "d1", cwd: "/home/me/dotfiles", lastPromptAt: recent(60 * 24 * 5) }),
      ],
      { [`${R}/main`]: "main", [`${R}/worktree-support`]: "wt" },
      sidebar,
    );
  }
  const repo = () =>
    within(tree())
      .getAllByTestId("sidebar-group")
      .find((li) => within(li).queryByText("pi-code") !== null) as HTMLElement;

  it("nests the main checkout and linked worktrees under a repo header", async () => {
    await renderSidebar();
    layoutBaseline();
    await waitFor(() => expect(labels()).toContain("old-spike"));
    // Checkouts by their latest prompt; the never-prompted worktree last.
    expect(labels()).toEqual(["pi-code", "main", "old-spike", "worktree-support", "dotfiles"]);
    expect(within(folder("main")).getByText("main", { selector: ".font-mono" })).toBeVisible();
    expect(within(folder("worktree-support")).getByText("wt")).toBeVisible();
    expect(within(folder("old-spike")).getByText("missing")).toBeVisible();
    // An expanded header shows only its container's marks; checkouts show their own.
    expect(marks("worktree-support")).toEqual(["Working"]);
    expect(marks("pi-code")).toEqual([]);
    expect(within(repo()).queryByText("Release checklist")).toBeNull();
  });

  it("offers Pin and New worktree on repos, Remove worktree on linked and missing worktrees", async () => {
    await renderSidebar();
    layoutBaseline();
    await waitFor(() => expect(labels()).toContain("old-spike"));
    expect(within(folder("pi-code")).getByRole("button", { name: "Pin pi-code" })).toBeVisible();
    expect(
      within(folder("pi-code")).getByRole("button", { name: "New worktree in pi-code" }),
    ).toBeVisible();
    expect(
      within(folder("worktree-support")).getByRole("button", {
        name: "Remove worktree pi-code/worktree-support",
      }),
    ).toBeVisible();
    expect(
      within(folder("old-spike")).getByRole("button", {
        name: "Remove worktree pi-code/old-spike",
      }),
    ).toBeVisible();
    expect(within(folder("main")).queryAllByRole("button")).toHaveLength(1);
    // A plain folder: its toggle and "+".
    expect(within(folder("dotfiles")).queryAllByRole("button")).toHaveLength(2);
    expect(
      within(folder("dotfiles")).getByRole("button", { name: "New conversation in dotfiles" }),
    ).toBeVisible();
  });

  it("collapses repo headers, from the chevron when the title selects; checkouts don't", async () => {
    const { calls } = await renderSidebar();
    layoutBaseline();
    await waitFor(() => expect(labels()).toContain("old-spike"));
    for (const label of ["main", "worktree-support"]) {
      expect(open(label)).not.toHaveAttribute("aria-expanded");
    }
    const user = userEvent.setup();
    await user.click(within(folder("pi-code")).getByRole("button", { name: "Toggle pi-code" }));
    await waitFor(() => expect(labels()).toEqual(["pi-code", "dotfiles"]));
    expect(patches(calls)).toEqual([{ collapsed: { [R]: true } }]);
    // Collapsed, it shows every folder's marks.
    expect(marks("pi-code")).toEqual(["Working"]);
  });

  it("spins a collapsed header while a resume runs in one of its hidden checkouts", async () => {
    const wt = `${R}/worktree-support`;
    await renderSidebar(`/folder?cwd=${encodeURIComponent(wt)}`, (call) =>
      call.url === "/api/agents" && call.method === "POST"
        ? [201, { agent: makeAgent({ id: "r1", cwd: wt, status: "starting" }) }]
        : undefined,
    );
    baseline(
      [],
      [
        session({ file: "mf", cwd: `${R}/main`, layout: layout("main") }),
        session({ file: "w1", cwd: wt, name: "Paused", layout: layout("worktree") }),
      ],
      {},
      { collapsed: [R] },
    );
    await waitFor(() => expect(labels()).toEqual(["pi-code"]));
    expect(marks("pi-code")).toEqual([]);
    const held = holdFetch(
      (input, init) => new URL(String(input)).pathname === "/api/agents" && init?.method === "POST",
    );
    const tabs = screen.getByRole("navigation", { name: "Conversation tabs" });
    await userEvent.setup().click(within(tabs).getByRole("button", { name: "Paused" }));
    await waitFor(() => expect(marks("pi-code")).toEqual(["Working"]));
    held[0]?.();
  });

  it("toggles a repo header without legacy conversations from its title", async () => {
    const { calls } = await renderSidebar();
    layoutBaseline({}, { legacy: false });
    await waitFor(() => expect(labels()).toContain("old-spike"));
    expect(within(folder("pi-code")).queryByRole("button", { name: "Toggle pi-code" })).toBeNull();
    expect(open("pi-code")).toHaveAttribute("aria-expanded", "true");
    await userEvent.setup().click(open("pi-code"));
    await waitFor(() => expect(labels()).toEqual(["pi-code", "dotfiles"]));
    expect(patches(calls)).toEqual([{ collapsed: { [R]: true } }]);
  });

  it("selects a legacy container from its header, opening its latest conversation", async () => {
    const { router, calls } = await renderSidebar("/", (call) =>
      call.url === "/api/agents" && call.method === "POST"
        ? [201, { agent: makeAgent({ id: "legacy", cwd: R, status: "starting" }) }]
        : undefined,
    );
    layoutBaseline();
    await waitFor(() => expect(labels()).toContain("old-spike"));
    await userEvent.setup().click(open("pi-code"));
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/legacy"));
    expect(calls.find((c) => c.url === "/api/agents")?.body).toEqual({ sessionFile: "c1" });
  });

  it("highlights the header of a legacy container that is the current folder", async () => {
    await renderSidebar(`/folder?cwd=${encodeURIComponent(R)}`);
    layoutBaseline();
    await waitFor(() => expect(open("pi-code")).toHaveAttribute("aria-current", "page"));
    expect(open("main")).not.toHaveAttribute("aria-current");
  });

  it("highlights the header of a collapsed repo holding the current folder, else the row", async () => {
    await renderSidebar("/agents/main-agent");
    layoutBaseline();
    await waitFor(() => expect(open("main")).toHaveAttribute("aria-current", "page"));
    expect(open("pi-code")).not.toHaveAttribute("aria-current");
    await userEvent
      .setup()
      .click(within(folder("pi-code")).getByRole("button", { name: "Toggle pi-code" }));
    await waitFor(() => expect(open("pi-code")).toHaveAttribute("aria-current", "page"));
  });

  it("shows a repo without linked worktrees as one row opening main, a header while it has legacy conversations", async () => {
    const { router } = await renderSidebar();
    const solo = "/home/me/Dev/atlas";
    const soloLayout = (role: RepoLayout["role"]): RepoLayout => ({
      repo: solo,
      role,
      main: `${solo}/main`,
      worktrees: solo,
    });
    const agents = [
      makeAgent({
        id: "atlas-main",
        cwd: `${solo}/main`,
        sessionName: "Atlas",
        attention: "input",
        layout: soloLayout("main"),
      }),
    ];
    const legacy = session({
      file: "al",
      cwd: solo,
      name: "Legacy",
      lastPromptAt: recent(1),
      layout: soloLayout("container"),
    });
    baseline(agents, [legacy], { [`${solo}/main`]: "trunk" });
    await waitFor(() => expect(labels()).toEqual(["atlas", "main"]));
    expect(within(folder("atlas")).getByRole("button", { name: "Toggle atlas" })).toBeVisible();
    // Expanded, the header marks only its container's conversations.
    expect(marks("atlas")).toEqual([]);
    expect(marks("main")).toEqual(["Needs input"]);

    // Its legacy conversation deleted: one row, the repo's label, opening main.
    act(() => FakeEventSource.latest().send({ type: "catalog", sessions: [] }));
    await waitFor(() => expect(labels()).toEqual(["atlas"]));
    expect(marks("atlas")).toEqual(["Needs input"]);
    expect(within(folder("atlas")).getByText("trunk")).toBeVisible();
    expect(within(folder("atlas")).getByRole("button", { name: "Pin atlas" })).toBeVisible();
    expect(
      within(folder("atlas")).getByRole("button", { name: "New worktree in atlas" }),
    ).toBeVisible();
    await userEvent.setup().click(open("atlas"));
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/atlas-main"));
  });

  it("removes a worktree from its row after confirming", async () => {
    const { calls } = await renderSidebar("/", (call) =>
      call.url === "/api/worktrees" && call.method === "DELETE" ? [204, null] : undefined,
    );
    layoutBaseline();
    const user = userEvent.setup();
    await user.click(
      await within(nav()).findByRole("button", {
        name: "Remove worktree pi-code/worktree-support",
      }),
    );
    const dialog = await screen.findByRole("dialog", { name: "Remove worktree-support?" });
    await user.click(within(dialog).getByRole("button", { name: "Remove" }));
    await waitFor(() =>
      expect(calls.find((c) => c.method === "DELETE")?.body).toEqual({
        path: `${R}/worktree-support`,
      }),
    );
  });

  it("creates a worktree from the repo row and navigates to its conversation", async () => {
    const { calls, router } = await renderSidebar("/", (call) =>
      call.url === "/api/worktrees" && call.method === "POST"
        ? [201, { agent: makeAgent({ id: "w1", status: "starting", cwd: `${R}/qa-wt` }) }]
        : undefined,
    );
    layoutBaseline();
    const user = userEvent.setup();
    await user.click(await within(nav()).findByRole("button", { name: "New worktree in pi-code" }));
    const sheet = await screen.findByTestId("new-worktree-sheet");
    await user.type(within(sheet).getByLabelText("Name"), "qa-wt{Enter}");
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/w1"));
    expect(calls.find((c) => c.url === "/api/worktrees")?.body).toEqual({
      repo: R,
      name: "qa-wt",
    });
  });

  it("pins a repo; folders have no pin", async () => {
    const { calls } = await renderSidebar();
    layoutBaseline();
    await waitFor(() => expect(labels()).toContain("dotfiles"));
    const user = userEvent.setup();
    // Only repos pin.
    expect(within(folder("dotfiles")).queryByRole("button", { name: /^Pin/ })).toBeNull();
    const pin = within(folder("pi-code")).getByRole("button", { name: "Pin pi-code" });
    expect(pin).toHaveAttribute("aria-pressed", "false");
    await user.click(pin);
    await waitFor(() =>
      expect(
        within(folder("pi-code")).getByRole("button", { name: "Pin pi-code" }),
      ).toHaveAttribute("aria-pressed", "true"),
    );
    expect(patches(calls)).toEqual([{ pinned: { [R]: true } }]);
  });

  it("uncollapses the repo of the conversation it opens", async () => {
    const { calls } = await renderSidebar("/agents/main-agent");
    layoutBaseline({ collapsed: [R] });
    await waitFor(() => expect(labels()).toContain("main"));
    expect(patches(calls)).toEqual([{ collapsed: { [R]: false } }]);
  });
});

describe("Sidebar footer", () => {
  it("shows the stream's connection, Open folder and Settings", async () => {
    const { router } = await renderSidebar();
    const connection = within(nav()).getByTestId("connection");
    expect(connection).toHaveAttribute("role", "status");
    baseline([]);
    await waitFor(() => expect(connection).toHaveAttribute("data-state", "live"));
    expect(connection.firstElementChild).toHaveClass("bg-status-online");
    expect(within(connection).getByText("Live")).toHaveClass("sr-only");
    act(() => FakeEventSource.latest().drop());
    await waitFor(() => expect(connection).toHaveAttribute("data-state", "reconnecting"));
    expect(within(connection).getByText("Reconnecting")).not.toHaveClass("sr-only");

    const user = userEvent.setup();
    await user.click(within(nav()).getByRole("button", { name: "Open folder" }));
    const picker = await screen.findByTestId("project-picker");
    expect(within(picker).getByRole("heading", { name: "Open folder" })).toBeInTheDocument();
    await user.keyboard("{Escape}");
    await user.click(within(nav()).getByRole("link", { name: "Settings" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/settings"));
  });
});
