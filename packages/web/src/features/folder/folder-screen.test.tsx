import type { AgentInfo, RepoLayout, SessionSummary } from "@pi-code/protocol";
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "@/App";
import { createQueryClient } from "@/lib/query-client";
import { DESKTOP_QUERY } from "@/lib/use-media-query";
import { createAppRouter } from "@/router";
import { stubMatchMedia } from "@/test/dom-stubs";
import { sendFrame } from "@/test/fake-event-source";
import { makeAgent, makeSnapshot } from "@/test/fixtures";
import { type FetchCall, stubFetch } from "@/test/render";

const R = "/home/me/Dev/pi-code";
const layout = (role: RepoLayout["role"], missing = false): RepoLayout => ({
  repo: R,
  role,
  main: `${R}/main`,
  worktrees: R,
  ...(missing ? { missing: true as const } : {}),
});

/** A linked worktree: the sidebar lists its conversations under its checkout row. */
const W = `${R}/notes`;

function session(patch: Partial<SessionSummary> & { file: string }): SessionSummary {
  return {
    id: patch.file,
    cwd: W,
    layout: layout("worktree"),
    createdAt: "2026-01-01T00:00:00.000Z",
    updatedAt: "2026-01-01T00:00:00.000Z",
    ...patch,
  };
}

function renderApp(
  path: string,
  agents: AgentInfo[] = [],
  handler?: (call: FetchCall) => [number, unknown] | undefined,
  { desktop = true }: { desktop?: boolean } = {},
) {
  stubMatchMedia((query) => desktop && query === DESKTOP_QUERY);
  const stub = stubFetch((call) => {
    const handled = handler?.(call);
    if (handled) return handled;
    const match = /^\/api\/agents\/([^/]+)\/snapshot$/.exec(call.url);
    const agent = agents.find((a) => a.id === match?.[1]);
    if (agent) return [200, makeSnapshot({ agent })];
    if (call.method === "DELETE") return [204, null];
    if (call.url === "/api/sessions") return [200, { sessions: [] }];
    return undefined;
  });
  const router = createAppRouter({ history: createMemoryHistory({ initialEntries: [path] }) });
  render(<App router={router} queryClient={createQueryClient()} />);
  return { router, calls: stub.calls };
}

function baseline(agents: AgentInfo[], sessions: SessionSummary[]) {
  sendFrame({
    type: "baseline",
    agents,
    sessions,
    branches: {},
    sidebar: { pinned: [], collapsed: [], mains: {} },
    prs: {},
  });
}

const folderPath = (cwd: string) => `/folder?cwd=${encodeURIComponent(cwd)}`;
const nav = () => screen.getByRole("navigation", { name: "Conversations" });
/** The sidebar's row titled `title`, if listed. */
const sidebarRow = (title: string) =>
  within(nav())
    .queryAllByTestId("sidebar-row")
    .find((row) => within(row).queryByText(title, { exact: true }) !== null);
/** A sidebar row's link or button. */
const opener = (title: string) => sidebarRow(title)?.firstElementChild as HTMLElement;
/** A sidebar row's `×` for `title`, the first one (a live row is also listed under Active). */
const deleteButton = async (title: string) =>
  (
    await screen.findAllByRole("button", { name: new RegExp(`^Delete ${title} \\(`) })
  )[0] as HTMLElement;
/** The folder screen's panel header. */
const header = () =>
  screen.getAllByTestId("desktop-panel")[0]?.querySelector("header") as HTMLElement;
/** Requests that start or resume pi. */
const starts = (calls: FetchCall[]) =>
  calls.filter((c) => c.method === "POST" && !c.url.endsWith("/ack"));

afterEach(() => vi.unstubAllGlobals());

describe("FolderScreen", () => {
  it("a folder on disk: its label and New conversation over one line, none current; nothing starts", async () => {
    const { calls } = renderApp(folderPath(W));
    baseline([], [session({ file: "/s/a.jsonl", name: "Draft" })]);
    expect(await screen.findByText("No conversation open in pi-code/notes")).toBeInTheDocument();
    expect(within(header()).getByRole("heading", { name: "pi-code/notes" })).toBeInTheDocument();
    await waitFor(() => expect(opener("Draft")).toBeEnabled());
    expect(opener("Draft")).not.toHaveAttribute("aria-current");
    expect(
      within(header()).getByRole("button", { name: "New conversation in pi-code/notes" }),
    ).toBeEnabled();
    expect(screen.queryByRole("button", { name: /^Review/ })).toBeNull();
    expect(starts(calls)).toEqual([]);
  });

  it("starts a conversation in the folder from New conversation, spinning meanwhile, then shows it", async () => {
    let release: () => void = () => {};
    const { router, calls } = renderApp(folderPath(W), [], (call) =>
      call.url === "/api/agents" && call.method === "POST"
        ? (new Promise<[number, unknown]>((resolve) => {
            release = () => resolve([201, { agent: makeAgent({ id: "n1", cwd: W }) }]);
          }) as never)
        : undefined,
    );
    baseline([], [session({ file: "/s/a.jsonl", name: "Draft" })]);
    await screen.findByText("No conversation open in pi-code/notes");
    const button = await within(header()).findByRole("button", {
      name: "New conversation in pi-code/notes",
    });
    await userEvent.setup().click(button);
    await waitFor(() => expect(button).toBeDisabled());
    expect(button.querySelector(".animate-spin")).not.toBeNull();
    expect(starts(calls).map((c) => [c.url, c.body])).toEqual([["/api/agents", { cwd: W }]]);
    release();
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/n1"));
  });

  it("a plain folder: its label and New conversation, and one line; nothing starts", async () => {
    const plain = "/home/me/plain";
    const { calls } = renderApp(folderPath(plain));
    baseline([], [session({ file: "/s/p.jsonl", cwd: plain, layout: undefined, name: "Draft" })]);
    expect(await screen.findByText("No conversation open in plain")).toBeInTheDocument();
    expect(within(header()).getByRole("heading", { name: "plain" })).toBeInTheDocument();
    expect(
      within(header()).getByRole("button", { name: "New conversation in plain" }),
    ).toBeEnabled();
    expect(starts(calls)).toEqual([]);
  });

  it("a missing folder: its rows disabled but deletable, no New conversation", async () => {
    renderApp(folderPath(`${R}/old`));
    baseline(
      [],
      [
        session({
          file: "/s/m.jsonl",
          cwd: `${R}/old`,
          name: "Gone",
          layout: layout("worktree", true),
        }),
      ],
    );
    expect(await screen.findByText("This folder is gone from disk.")).toBeInTheDocument();
    expect(opener("Gone")).toBeDisabled();
    expect(
      within(sidebarRow("Gone") as HTMLElement).getByRole("button", { name: /^Delete Gone/ }),
    ).toBeEnabled();
    expect(within(header()).queryByRole("button", { name: /^New conversation in/ })).toBeNull();
  });

  it("on phones: the phone header, whose back leaves for / without a previous entry", async () => {
    const { router } = renderApp(folderPath(W), [], undefined, { desktop: false });
    baseline([], [session({ file: "/s/a.jsonl", name: "Draft" })]);
    expect(await screen.findByText("No conversation open in pi-code/notes")).toBeInTheDocument();
    const header = screen.getByTestId("phone-header");
    expect(within(header).getByRole("heading", { name: "pi-code/notes" })).toBeInTheDocument();
    await userEvent.setup().click(within(header).getByRole("link", { name: "Back" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/"));
    expect(router.history.location.state.__TSR_index).toBe(0);
  });

  it("a container: its legacy rows, no New conversation", async () => {
    renderApp(folderPath(R));
    baseline(
      [],
      [session({ file: "/s/c.jsonl", cwd: R, name: "Legacy", layout: layout("container") })],
    );
    expect(
      await screen.findByText("Conversations start in a checkout: main or a linked worktree."),
    ).toBeInTheDocument();
    await waitFor(() => expect(opener("Legacy")).toBeEnabled());
    expect(within(header()).queryByRole("button", { name: /^New conversation in/ })).toBeNull();
  });

  it.each([
    [
      "a missing folder",
      `${R}/old`,
      layout("worktree", true),
      "This folder is gone from disk.",
      false,
    ],
    [
      "a container",
      R,
      layout("container"),
      "Conversations start in a checkout: main or a linked worktree.",
      false,
    ],
    ["a folder on disk", W, layout("worktree"), "No conversation open in pi-code/notes", true],
  ])(
    "keeps %s as it was once its last conversation leaves the overview",
    async (_, cwd, kind, line, plus) => {
      renderApp(folderPath(cwd));
      baseline([], [session({ file: "/s/x.jsonl", cwd, name: "Last", layout: kind })]);
      expect(await screen.findByText(line)).toBeInTheDocument();
      await waitFor(() => expect(sidebarRow("Last")).toBeDefined());
      sendFrame({ type: "catalog", sessions: [] });
      await waitFor(() => expect(sidebarRow("Last")).toBeUndefined());
      expect(screen.getByText(line)).toBeInTheDocument();
      expect(screen.queryAllByRole("button", { name: /^New conversation in/ })).toHaveLength(
        plus ? 1 : 0,
      );
    },
  );

  it("offers no + in a folder the overview has never held", async () => {
    renderApp(folderPath("/home/me/typed"));
    baseline([], []);
    expect(await screen.findByText("No conversation open in typed")).toBeInTheDocument();
    expect(within(header()).queryByRole("button", { name: /^New conversation in/ })).toBeNull();
  });

  it("disables the sidebar's rows while a resume runs, spinning the one resuming", async () => {
    let release: () => void = () => {};
    const { router, calls } = renderApp(folderPath(W), [], (call) =>
      call.url === "/api/agents" && call.method === "POST"
        ? (new Promise<[number, unknown]>((resolve) => {
            release = () => resolve([201, { agent: makeAgent({ id: "a9" }) }]);
          }) as never)
        : undefined,
    );
    baseline(
      [],
      [
        session({ file: "/s/a.jsonl", name: "Draft" }),
        session({ file: "/s/o.jsonl", cwd: `${R}/other`, name: "Elsewhere" }),
      ],
    );
    const user = userEvent.setup();
    await waitFor(() => expect(opener("Draft")).toBeEnabled());
    await user.click(opener("Draft"));
    await waitFor(() => expect(starts(calls)).toHaveLength(1));
    expect(
      within(sidebarRow("Draft") as HTMLElement).getByRole("img", { name: "Working" }),
    ).toBeInTheDocument();
    expect(opener("Elsewhere")).toBeDisabled();
    release();
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/a9"));
  });

  it("without a cwd, goes Home", async () => {
    const { router } = renderApp("/folder");
    await waitFor(() => expect(router.state.location.pathname).toBe("/"));
  });

  it("is where deleting the conversation on screen lands, its other conversations kept", async () => {
    const doomed = makeAgent({
      id: "a1",
      cwd: W,
      layout: layout("worktree"),
      sessionName: "Doomed",
      sessionFile: "/s/d.jsonl",
    });
    const { router, calls } = renderApp("/agents/a1", [doomed]);
    baseline(
      [doomed],
      [session({ file: "/s/d.jsonl" }), session({ file: "/s/k.jsonl", name: "Kept" })],
    );
    const user = userEvent.setup();
    await user.click(await deleteButton("Doomed"));
    await user.click(
      within(await screen.findByRole("dialog", { name: "Delete Doomed?" })).getByRole("button", {
        name: "Delete",
      }),
    );
    await waitFor(() => expect(router.state.location.pathname).toBe("/folder"));
    expect(router.state.location.search).toEqual({ cwd: W });
    expect(await screen.findByText("No conversation open in pi-code/notes")).toBeInTheDocument();
    expect(opener("Kept")).not.toHaveAttribute("aria-current");
    expect(starts(calls)).toEqual([]);
  });

  it.each([
    ["a folder on disk, with +", W, layout("worktree"), "No conversation open in pi-code/notes", 1],
    ["a missing folder", `${R}/old`, layout("worktree", true), "This folder is gone from disk.", 0],
  ])(
    "shows %s after deleting its last conversation, the overview dropping it first",
    async (_, cwd, kind, line, plus) => {
      const last = makeAgent({
        id: "a1",
        cwd,
        sessionName: "Last",
        sessionFile: "/s/l.jsonl",
        layout: kind,
      });
      // The server closes the agent and refreshes the catalog before answering the DELETE.
      const { router } = renderApp("/agents/a1", [last], (call) => {
        if (call.method !== "DELETE") return undefined;
        sendFrame({ type: "agent_closed", agentId: "a1" });
        sendFrame({ type: "catalog", sessions: [] });
        return [204, null];
      });
      baseline([last], [session({ file: "/s/l.jsonl", cwd, layout: kind })]);
      const user = userEvent.setup();
      await user.click(await deleteButton("Last"));
      await user.click(
        within(await screen.findByRole("dialog")).getByRole("button", { name: "Delete" }),
      );
      await waitFor(() => expect(router.state.location.pathname).toBe("/folder"));
      expect(await screen.findByText(line)).toBeInTheDocument();
      expect(sidebarRow("Last")).toBeUndefined();
      expect(screen.queryAllByRole("button", { name: /^New conversation in/ })).toHaveLength(plus);
    },
  );

  it("shows a container's other legacy conversations after deleting the one on screen", async () => {
    const legacy = makeAgent({
      id: "a1",
      cwd: R,
      sessionName: "Legacy one",
      sessionFile: "/s/l.jsonl",
      layout: layout("container"),
    });
    const { router } = renderApp("/agents/a1", [legacy]);
    baseline(
      [legacy],
      [
        session({ file: "/s/l.jsonl", cwd: R, layout: layout("container") }),
        session({ file: "/s/k.jsonl", cwd: R, name: "Legacy two", layout: layout("container") }),
      ],
    );
    const user = userEvent.setup();
    await user.click(await deleteButton("Legacy one"));
    await user.click(
      within(await screen.findByRole("dialog")).getByRole("button", { name: "Delete" }),
    );
    await waitFor(() => expect(router.state.location.pathname).toBe("/folder"));
    expect(router.state.location.search).toEqual({ cwd: R });
    expect(
      await screen.findByText("Conversations start in a checkout: main or a linked worktree."),
    ).toBeInTheDocument();
    expect(opener("Legacy two")).toBeEnabled();
  });

  it("goes Home instead once a container is left without conversations", async () => {
    const legacy = makeAgent({
      id: "a1",
      cwd: R,
      sessionName: "Last legacy",
      sessionFile: "/s/l.jsonl",
      layout: layout("container"),
    });
    const { router } = renderApp("/agents/a1", [legacy]);
    baseline([legacy], [session({ file: "/s/l.jsonl", cwd: R, layout: layout("container") })]);
    const user = userEvent.setup();
    await user.click(await deleteButton("Last legacy"));
    await user.click(
      within(await screen.findByRole("dialog")).getByRole("button", { name: "Delete" }),
    );
    await waitFor(() => expect(router.state.location.pathname).toBe("/"));
  });

  it("goes Home after deleting a container's last legacy conversation from its folder screen", async () => {
    const { router } = renderApp(folderPath(R), [], (call) => {
      if (call.method !== "DELETE") return undefined;
      sendFrame({ type: "catalog", sessions: [] });
      return [204, null];
    });
    baseline(
      [],
      [session({ file: "/s/c.jsonl", cwd: R, name: "Legacy", layout: layout("container") })],
    );
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: /^Delete Legacy/ }));
    await user.click(
      within(await screen.findByRole("dialog")).getByRole("button", { name: "Delete" }),
    );
    await waitFor(() => expect(router.state.location.pathname).toBe("/"));
  });
});
