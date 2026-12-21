import type { AgentInfo, ProjectSummary, RepoLayout } from "@pi-code/protocol";
import { createMemoryHistory } from "@tanstack/react-router";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "@/App";
import { createQueryClient } from "@/lib/query-client";
import { DESKTOP_QUERY } from "@/lib/use-media-query";
import { createAppRouter } from "@/router";
import { stubMatchMedia } from "@/test/dom-stubs";
import { sendFrame } from "@/test/fake-event-source";
import { makeAgent, makeSnapshot } from "@/test/fixtures";
import { type FetchCall, stubFetch } from "@/test/render";
import { stubUserAgent, USER_AGENTS } from "@/test/user-agents";
import { APP_QUERY } from "./keymap";

// Active order: prompted first by last prompt, then the rest newest started first.
const alpha = makeAgent({
  id: "a1",
  cwd: "/home/me/alpha",
  sessionName: "Alpha work",
  sessionFile: "/s/alpha.jsonl",
  startedAt: "2026-01-01T08:00:00.000Z",
});
const beta = makeAgent({
  id: "a2",
  cwd: "/home/me/beta",
  sessionName: "Beta work",
  startedAt: "2026-01-01T12:00:00.000Z",
});
const gamma = makeAgent({
  id: "a3",
  cwd: "/home/me/gamma",
  sessionName: "Gamma work",
  startedAt: "2026-01-01T09:00:00.000Z",
});
const exited = makeAgent({
  id: "a4",
  cwd: "/home/me/delta",
  sessionName: "Delta work",
  status: "exited",
  startedAt: "2026-01-01T13:00:00.000Z",
});
const everyAgent = [alpha, beta, gamma, exited];

/**
 * One linked worktree's conversations, none prompted, by creation: p1, p2 (exited), s3 (a
 * session), p4, s5 (missing); the sidebar lists them newest first: s5, p4, s3, p2, p1.
 */
const PROJ = "/home/me/repo/proj";
const layout: RepoLayout = {
  repo: "/home/me/repo",
  role: "worktree",
  main: "/home/me/repo/main",
  worktrees: "/home/me/repo",
};
const p1 = makeAgent({ id: "p1", cwd: PROJ, layout, sessionName: "One", startedAt: hour(8) });
const p2 = makeAgent({
  id: "p2",
  cwd: PROJ,
  layout,
  sessionName: "Two",
  status: "exited",
  startedAt: hour(9),
});
const p4 = makeAgent({ id: "p4", cwd: PROJ, layout, sessionName: "Four", startedAt: hour(11) });
const folderAgents = [p1, p2, p4, beta];
const folderSessions = [
  { file: "/s/s3.jsonl", id: "s3", cwd: PROJ, layout, createdAt: hour(10), firstMessage: "Three" },
  { file: "/s/s5.jsonl", id: "s5", cwd: PROJ, layout, createdAt: hour(12), missing: true as const },
];

function hour(hour: number): string {
  return `2026-01-01T${String(hour).padStart(2, "0")}:00:00.000Z`;
}

const repoProject: ProjectSummary = {
  cwd: "/home/me/repo/main",
  sessionCount: 2,
  createdAt: "2026-01-01T00:00:00.000Z",
  isGitRepo: true,
  layout: {
    repo: "/home/me/repo",
    role: "main",
    main: "/home/me/repo/main",
    worktrees: "/home/me/repo",
  },
};

function renderApp(
  path: string,
  {
    desktop = true,
    resumed,
  }: {
    desktop?: boolean;
    /** Answers `POST /api/agents` in place of an immediate p3. */
    resumed?: Promise<[number, unknown]>;
  } = {},
) {
  stubMatchMedia((query) => (desktop && query === DESKTOP_QUERY) || app(query));
  const stub = stubFetch((call) => {
    const match = /^\/api\/agents\/(\w\d)\/snapshot$/.exec(call.url);
    const agent = [...everyAgent, ...folderAgents].find((a) => a.id === match?.[1]);
    if (agent) return [200, makeSnapshot({ agent })];
    if (call.url === "/api/agents/gone/snapshot") {
      return [404, { error: { code: "agent_not_found", message: "no agent gone" } }];
    }
    if (call.url === "/api/agents/p2/restart") {
      return [200, { agent: { ...p2, status: "starting" } }];
    }
    if (call.url === "/api/agents" && call.method === "POST") {
      if (resumed) return resumed as never;
      return [
        201,
        { agent: makeAgent({ id: "p3", cwd: PROJ, layout, sessionFile: "/s/s3.jsonl" }) },
      ];
    }
    if (/^\/api\/agents\/a\d\/git\/diff$/.test(call.url)) return [200, { files: [] }];
    if (call.url === "/api/projects") return [200, { projects: [repoProject] }];
    if (call.url === "/api/fs/dirs") return [200, { dirs: [] }];
    if (call.url === "/api/sessions") return [200, { sessions: [] }];
    return undefined;
  });
  const router = createAppRouter({ history: createMemoryHistory({ initialEntries: [path] }) });
  render(<App router={router} queryClient={createQueryClient()} />);
  calls = stub.calls;
  return router;
}

let calls: FetchCall[] = [];
const nav = () => screen.getByRole("navigation", { name: "Conversations" });
/** The sidebar row titled `title`. */
const sidebarRow = (title: string) =>
  waitFor(() => {
    const found = within(nav())
      .getAllByTestId("sidebar-row")
      .find((row) => within(row).queryByText(title) !== null);
    if (!found) throw new Error(`no row ${title}`);
    return found;
  });
/** Restarts and opens. */
const posts = () =>
  calls.filter((c) => c.method === "POST" && !c.url.endsWith("/ack")).map((c) => [c.url, c.body]);

let app = (_query: string) => false;

function folderBaseline() {
  sendFrame({
    type: "baseline",
    agents: folderAgents,
    sessions: folderSessions,
    branches: {},
    sidebar: { pinned: [], collapsed: [], mains: {} },
    prs: {},
  });
}

function baseline(agents: AgentInfo[] = everyAgent) {
  sendFrame({
    type: "baseline",
    agents,
    sessions: [
      {
        file: "/s/alpha.jsonl",
        id: "alpha",
        cwd: alpha.cwd,
        createdAt: "2026-01-01T08:00:00.000Z",
        lastPromptAt: "2026-01-01T10:00:00.000Z",
      },
    ],
    branches: {},
    sidebar: { pinned: [], collapsed: [], mains: {} },
    prs: {},
  });
}

const press = (init: KeyboardEventInit) =>
  fireEvent.keyDown(document.activeElement ?? document.body, init);
const leader = (key: string, code = `Key${key.toUpperCase()}`) => {
  press({ key: "k", code: "KeyK", metaKey: true });
  press({ key, code });
};
const digit = (n: number) => leader(String(n), `Digit${n}`);
const next = () => leader("]", "BracketRight");
const previous = () => leader("[", "BracketLeft");

async function at(router: ReturnType<typeof renderApp>, pathname: string) {
  await waitFor(() => expect(router.state.location.pathname).toBe(pathname));
}

beforeEach(() => {
  stubUserAgent(USER_AGENTS.macChrome);
  app = () => false;
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("go to conversation", () => {
  it("opens the Active row at a position; an empty one does nothing", async () => {
    const router = renderApp("/");
    await screen.findByRole("navigation", { name: "Conversations" });
    baseline();
    digit(2);
    await at(router, "/agents/a2");
    digit(1);
    await at(router, "/agents/a1");
    digit(3);
    await at(router, "/agents/a3");
    digit(4);
    expect(router.history.location.pathname).toBe("/agents/a3");
  });

  it("takes ⌘1–9 directly in the Chrome app window", async () => {
    app = (query) => query === APP_QUERY;
    const router = renderApp("/");
    await screen.findByRole("navigation", { name: "Conversations" });
    baseline();
    press({ key: "3", code: "Digit3", metaKey: true });
    await at(router, "/agents/a3");
  });

  it("opens the same positions with the sidebar collapsed, the strip's numbers", async () => {
    const router = renderApp("/settings");
    await screen.findByRole("navigation", { name: "Conversations" });
    await userEvent.setup().click(screen.getByRole("button", { name: "Toggle sidebar" }));
    baseline();
    const strip = await screen.findByRole("navigation", { name: "Active conversations" });
    await waitFor(() => expect(within(strip).getAllByRole("link")).toHaveLength(3));
    digit(2);
    await at(router, "/agents/a2");
    expect(within(strip).getByRole("link", { name: /^2 / })).toHaveAttribute(
      "aria-current",
      "page",
    );
    digit(3);
    await at(router, "/agents/a3");
  });
});

describe("previous and next", () => {
  it("step through the current folder's conversations in the sidebar's order, wrapping, skipping disabled ones", async () => {
    const live = folderAgents.filter((agent) => agent.status !== "exited");
    const router = renderApp("/agents/p1");
    await screen.findByRole("heading", { name: "One" });
    sendFrame({
      type: "baseline",
      agents: live,
      sessions: folderSessions.filter((session) => session.missing),
      branches: {},
      sidebar: { pinned: [], collapsed: [], mains: {} },
      prs: {},
    });
    await sidebarRow("Four");
    // p1 is last: wrapping to the first that opens, p4 (s5 is in a missing folder).
    next();
    await at(router, "/agents/p4");
    next();
    await at(router, "/agents/p1");
    previous();
    await at(router, "/agents/p4");
    previous();
    await at(router, "/agents/p1");
    expect(posts()).toEqual([]);
  });

  it("restart an exited agent and resume a session they step onto", async () => {
    const router = renderApp("/agents/p1");
    await screen.findByRole("heading", { name: "One" });
    folderBaseline();
    await sidebarRow("Four");
    previous();
    await at(router, "/agents/p2");
    expect(posts()).toEqual([["/api/agents/p2/restart", {}]]);
    previous();
    await at(router, "/agents/p3");
    expect(posts().at(-1)).toEqual(["/api/agents", { sessionFile: "/s/s3.jsonl" }]);
  });

  it("spin the session row they resume, stepping no further until it opens", async () => {
    let release: () => void = () => {};
    const resumed = new Promise<[number, unknown]>((resolve) => {
      release = () =>
        resolve([
          201,
          { agent: makeAgent({ id: "p3", cwd: PROJ, layout, sessionFile: "/s/s3.jsonl" }) },
        ]);
    });
    const router = renderApp("/agents/p1", { resumed });
    await screen.findByRole("heading", { name: "One" });
    folderBaseline();
    await sidebarRow("Four");
    previous();
    await at(router, "/agents/p2");
    previous();
    const three = await sidebarRow("Three");
    await waitFor(() => expect(within(three).getByRole("img", { name: "Working" })).toBeVisible());
    previous();
    expect(router.history.location.pathname).toBe("/agents/p2");
    release();
    await at(router, "/agents/p3");
    expect(posts()).toEqual([
      ["/api/agents/p2/restart", {}],
      ["/api/agents", { sessionFile: "/s/s3.jsonl" }],
    ]);
  });

  it("step in from /folder: next opens the first row that opens, previous the last", async () => {
    const router = renderApp(`/folder?cwd=${encodeURIComponent(PROJ)}`);
    await screen.findByText("No conversation open in proj");
    folderBaseline();
    await sidebarRow("Four");
    next();
    await at(router, "/agents/p4");
    await router.navigate({ to: "/folder", search: { cwd: PROJ } });
    previous();
    await at(router, "/agents/p1");
    expect(posts()).toEqual([]);
  });

  it("do nothing on an exited conversation that is its folder's only one that opens", async () => {
    const router = renderApp("/agents/p2");
    await screen.findByRole("heading", { name: "Two" });
    sendFrame({
      type: "baseline",
      agents: [p2],
      sessions: folderSessions.filter((session) => session.missing),
      branches: {},
      sidebar: { pinned: [], collapsed: [], mains: {} },
      prs: {},
    });
    await sidebarRow("Two");
    next();
    previous();
    await act(() => new Promise((resolve) => setTimeout(resolve, 0)));
    expect(router.history.location.pathname).toBe("/agents/p2");
    expect(posts()).toEqual([]);
  });

  it.each([
    ["Home", "/"],
    ["Settings", "/settings"],
    ["Sessions", "/sessions"],
    ["a closed conversation", "/agents/gone"],
  ])("do nothing from %s, without a current folder", async (_, path) => {
    const router = renderApp(path);
    await screen.findByRole("navigation", { name: "Conversations" });
    folderBaseline();
    await screen.findAllByText("One");
    next();
    previous();
    // With no blocker, a navigation reaches the history synchronously; the router state lags.
    expect(router.history.location.pathname).toBe(path);
    // A restart or resume is a mutation, which reaches fetch only after a few microtasks.
    await act(() => new Promise((resolve) => setTimeout(resolve, 0)));
    expect(posts()).toEqual([]);
  });

  it("do nothing with no live agent", async () => {
    const router = renderApp("/settings");
    await screen.findByRole("navigation", { name: "Conversations" });
    baseline([exited]);
    next();
    previous();
    digit(1);
    expect(router.history.location.pathname).toBe("/settings");
  });
});

describe("new conversation", () => {
  it("opens the project picker in place with the sidebar closed", async () => {
    const router = renderApp("/settings");
    await screen.findByRole("heading", { name: "Settings" });
    await userEvent.setup().click(screen.getByRole("button", { name: "Toggle sidebar" }));
    expect(screen.queryByRole("navigation", { name: "Conversations" })).toBeNull();
    leader("c");
    const picker = await screen.findByTestId("project-picker");
    // Every repo project's group has New worktree, which needs the worktree provider.
    expect(
      await within(picker).findByRole("button", { name: "New worktree in repo" }),
    ).toBeInTheDocument();
    press({ key: "Escape", code: "Escape" });
    await waitFor(() => expect(screen.queryByTestId("project-picker")).toBeNull());
    expect(router.state.location.pathname).toBe("/settings");
  });

  it("opens the project picker at phone sizes", async () => {
    renderApp("/settings", { desktop: false });
    await screen.findByRole("heading", { name: "Settings" });
    leader("c");
    expect(await screen.findByTestId("project-picker")).toBeInTheDocument();
  });
});
