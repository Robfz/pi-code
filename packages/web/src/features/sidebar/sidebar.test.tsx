import {
  type AgentInfo,
  applySidebarPatch,
  type PrAttachments,
  type RepoLayout,
  type SessionSummary,
  type SidebarPatch,
  type SidebarView,
} from "@pi-code/protocol";
import { createMemoryHistory } from "@tanstack/react-router";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "@/App";
import { createQueryClient } from "@/lib/query-client";
import { DESKTOP_QUERY } from "@/lib/use-media-query";
import { RELATIVE_TIME_TICK_MS } from "@/lib/use-now";
import { createAppRouter } from "@/router";
import { useUiPrefs } from "@/store/ui-prefs";
import { stubMatchMedia } from "@/test/dom-stubs";
import { FakeEventSource, sendFrame } from "@/test/fake-event-source";
import { makeAgent, makePr, makeSnapshot } from "@/test/fixtures";
import { type FetchCall, stubFetch } from "@/test/render";

/** Renders of the shared row's content: one per conversation row that renders. */
const rowRenders = vi.hoisted(() => ({ count: 0 }));
vi.mock("@/components/conversation-row", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/components/conversation-row")>();
  return {
    ...actual,
    ConversationRowContent: (props: Parameters<typeof actual.ConversationRowContent>[0]) => {
      rowRenders.count++;
      return actual.ConversationRowContent(props);
    },
  };
});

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
const needsYou = () => within(nav()).getByRole("region", { name: "Needs you" });
const active = () => within(nav()).getByRole("region", { name: "Active" });
const tree = () => within(nav()).getByRole("list", { name: "Folders" });
/** The tree's label row named `label`: a group's label or a checkout's row. */
const folder = (label: string) => {
  const found = within(tree())
    .getAllByTestId("sidebar-folder")
    .find((row) => within(row).getAllByTestId("sidebar-folder-label")[0]?.textContent === label);
  if (!found) throw new Error(`no folder row ${label}`);
  return found;
};
/** A label row's button (a group label's collapse toggle, a checkout's select button). */
const open = (label: string) => folder(label).querySelector("button") as HTMLButtonElement;
/** The tree's group (a repo or a plain folder) whose label is `label`. */
const group = (label: string) =>
  folder(label).closest('[data-testid="sidebar-group"]') as HTMLElement;
/** The conversation rows under the group or checkout labelled `label`. */
const rows = (label: string) =>
  within(folder(label).parentElement as HTMLElement).queryAllByTestId("sidebar-row");
const titleOf = (row: HTMLElement) => within(row).getByTestId("conversation-row-title").textContent;
const titles = (label: string) => rows(label).map(titleOf);
/** The row titled `title` under the group or checkout `label`. */
const row = (label: string, title: string) => {
  const found = rows(label).find((r) => titleOf(r) === title);
  if (!found) throw new Error(`no row ${title} under ${label}`);
  return found;
};
/** A row's link or button. */
const opener = (label: string, title: string) => row(label, title).firstElementChild as HTMLElement;
const needsTitles = () => within(needsYou()).queryAllByTestId("sidebar-row").map(titleOf);
const activeTitles = () => within(active()).queryAllByTestId("sidebar-row").map(titleOf);
/** The row titled `title` under Active. */
const activeRow = (title: string) => {
  const found = within(active())
    .getAllByTestId("sidebar-row")
    .find((r) => titleOf(r) === title);
  if (!found) throw new Error(`no row ${title} under Active`);
  return found;
};
const labels = () =>
  within(tree())
    .queryAllByTestId("sidebar-folder-label")
    .map((label) => label.textContent);
const marks = (label: string) =>
  within(open(label))
    .queryAllByRole("img")
    .map((mark) => mark.getAttribute("aria-label"));
const chip = (name: RegExp) =>
  within(within(nav()).getByRole("group", { name: "Filter" })).getByRole("button", { name });
const patches = (calls: FetchCall[]) =>
  calls.filter((c) => c.url === "/api/sidebar" && c.method === "PATCH").map((c) => c.body);

beforeEach(() => {
  // jsdom lacks it; the palette's cmdk list scrolls its selected item into view.
  Element.prototype.scrollIntoView = () => {};
});
afterEach(() => {
  vi.unstubAllGlobals();
  delete (Element.prototype as Partial<Element>).scrollIntoView;
});

const R = "/home/me/Dev/pi-code";
const layout = (role: RepoLayout["role"], missing = false): RepoLayout => ({
  repo: R,
  role,
  main: `${R}/main`,
  worktrees: R,
  ...(missing ? { missing: true as const } : {}),
});

describe("Sidebar tree", () => {
  it("lists each folder's conversations under its label as two-line rows", async () => {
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
    // Live agents' rows are under Active, and in their folders too.
    expect(activeTitles()).toEqual(["Desktop design doc", "Phoenix"]);
    expect(titles("pi-code")).toEqual(["Desktop design doc", "Refactor catalog"]);
    expect(titles("phoenix/phoenix")).toEqual(["Old phoenix"]);
    expect(titles("Kepi/phoenix")).toEqual(["Phoenix"]);
    // The label's branch shows only beside a folder with a live agent.
    expect(within(folder("pi-code")).getByText("main")).toBeInTheDocument();
    expect(within(folder("phoenix/phoenix")).queryByText("stale")).toBeNull();
    expect(within(folder("pi-code")).getByText("pi-code")).toHaveAttribute(
      "title",
      "/home/me/pi-code",
    );
    expect(within(nav()).queryByRole("region", { name: "Needs you" })).toBeNull();
    // A folder whose conversations are all under Active keeps them, its label and "+".
    expect(
      within(folder("Kepi/phoenix")).getByRole("button", {
        name: "New conversation in Kepi/phoenix",
      }),
    ).toBeInTheDocument();

    // A row: status, title, then the meta line with the branch, the folder's label outside its
    // group, and the last prompt at its end; no PR chip. A live agent's links.
    const design = activeRow("Desktop design doc");
    expect(design.firstElementChild).toHaveAttribute("href", "/agents/a1");
    expect(design).not.toHaveTextContent("#42");
    expect(design).toHaveTextContent(/^Desktop design docmain · pi-code3m ago/);
    expect(within(design).getByRole("img", { name: "Idle" })).toBeInTheDocument();
    // In its folder, its meta doesn't name the folder.
    expect(row("pi-code", "Desktop design doc")).toHaveTextContent(/^Desktop design docmain3m ago/);
    expect(row("phoenix/phoenix", "Old phoenix")).toHaveTextContent(/^Old phoenixstale1h ago/);
    expect(opener("pi-code", "Refactor catalog").tagName).toBe("BUTTON");
    expect(
      within(row("pi-code", "Refactor catalog")).getByRole("img", { name: "Closed" }),
    ).toBeInTheDocument();
  });

  it("has the search button and New conversation; a plain folder has + and a × on each row", async () => {
    await renderSidebar();
    baseline(
      [makeAgent({ id: "a1", sessionName: "Running" })],
      [session({ file: "f", name: "Past", lastPromptAt: recent(1) })],
    );
    await waitFor(() => expect(titles("project")).toEqual(["Past", "Running"]));
    expect(activeTitles()).toEqual(["Running"]);
    const search = within(nav()).getByRole("button", { name: "Search" });
    // jsdom's user agent is neither Apple's nor Chrome's, and its window a tab.
    expect(search).toHaveAttribute("title", "Search (Ctrl+Shift+P)");
    expect(search).toHaveTextContent("");
    // Right before New conversation.
    expect(search.nextElementSibling).toBe(
      within(nav()).getByRole("button", { name: "New conversation" }),
    );
    const user = userEvent.setup();
    await user.click(search);
    const palette = await screen.findByRole("dialog", { name: "Search or jump" });
    expect(within(palette).getByRole("combobox", { name: "Search or jump" })).toHaveFocus();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await user.click(within(nav()).getByRole("button", { name: "New conversation" }));
    const picker = await screen.findByTestId("project-picker");
    expect(within(picker).getByRole("heading", { name: "New conversation" })).toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(
      within(folder("project")).getByRole("button", { name: "New conversation in project" }),
    ).toBeEnabled();
    expect(
      within(group("project"))
        .getAllByRole("button", { name: /^Delete/ })
        .map((button) => button.getAttribute("aria-label")),
    ).toEqual(["Delete Past (project)", "Delete Running (project)"]);
    expect(
      within(activeRow("Running")).getByRole("button", { name: "Delete Running (project)" }),
    ).toBeInTheDocument();
    // With a fine pointer the × shows on the current, hovered or focused row only.
    expect(within(row("project", "Past")).getByRole("button", { name: /^Delete/ })).toHaveClass(
      "pointer-fine:not-group-hover/row:not-group-has-focus-visible/row:opacity-0",
    );
  });

  it("lists the rows needing input or failed under Needs you first, and in their groups", async () => {
    await renderSidebar();
    baseline(
      [
        makeAgent({ id: "i", cwd: "/home/me/alpha", sessionName: "Asks", attention: "input" }),
        makeAgent({ id: "f", cwd: "/home/me/beta", sessionName: "Broke", attention: "failed" }),
        makeAgent({ id: "w", cwd: "/home/me/alpha", sessionName: "Busy", isStreaming: true }),
        makeAgent({ id: "g", cwd: "/home/me/gamma", sessionName: "Lonely", attention: "input" }),
      ],
      [session({ file: "p", cwd: "/home/me/alpha", name: "Past" })],
    );
    await waitFor(() => expect(needsTitles()).toHaveLength(3));
    expect(needsTitles()).toEqual(expect.arrayContaining(["Asks", "Broke", "Lonely"]));
    // Needs you comes before Active, Active before the groups.
    expect(
      needsYou().compareDocumentPosition(active()) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    expect(
      active().compareDocumentPosition(tree()) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    // A live agent needing the user is only under Needs you.
    expect(activeTitles()).toEqual(["Busy"]);
    // Its rows' meta: the status in its colour, then the folder.
    const asks = within(needsYou())
      .getAllByTestId("sidebar-row")
      .find((r) => titleOf(r) === "Asks");
    expect(asks).toHaveTextContent("Waiting for you · alpha");
    expect(within(asks as HTMLElement).getByText("Waiting for you")).toHaveClass(
      "text-status-input-text",
    );
    // Each stays in its folder too, a folder whose only row needs the user included.
    expect(titles("alpha")).toEqual(["Asks", "Busy", "Past"]);
    expect(titles("beta")).toEqual(["Broke"]);
    expect(titles("gamma")).toEqual(["Lonely"]);
    // In its folder, its meta doesn't name the folder.
    expect(row("alpha", "Asks")).toHaveTextContent("Waiting for you");
    expect(row("alpha", "Asks")).not.toHaveTextContent("· alpha");
    // Answered, the live row moves to Active, staying in its folder.
    act(() =>
      FakeEventSource.latest().send({
        type: "agent",
        agent: makeAgent({ id: "i", cwd: "/home/me/alpha", sessionName: "Asks" }),
      }),
    );
    await waitFor(() => expect(activeTitles()).toEqual(expect.arrayContaining(["Asks", "Busy"])));
    expect(needsTitles()).not.toContain("Asks");
    expect(titles("alpha")).toEqual(["Asks", "Busy", "Past"]);
  });

  it("filters by status with the chips, counting as the inbox tiles; the selected one returns to All", async () => {
    await renderSidebar();
    baseline(
      [
        makeAgent({ id: "w", cwd: "/home/me/alpha", sessionName: "Busy", isStreaming: true }),
        makeAgent({ id: "i", cwd: "/home/me/alpha", sessionName: "Asks", attention: "input" }),
        makeAgent({ id: "f", cwd: "/home/me/beta", sessionName: "Broke", attention: "failed" }),
        makeAgent({
          id: "d",
          cwd: "/home/me/beta",
          sessionName: "Shipped",
          attention: "finished",
          status: "exited",
        }),
        makeAgent({ id: "q", cwd: "/home/me/gamma", sessionName: "Quiet" }),
      ],
      [session({ file: "p", cwd: "/home/me/gamma", name: "Past" })],
    );
    await waitFor(() => expect(chip(/^All/)).toHaveAccessibleName("All, 6"));
    expect(chip(/^Working/)).toHaveAccessibleName("Working, 1");
    expect(chip(/^Needs you/)).toHaveAccessibleName("Needs you, 2");
    expect(chip(/^Done/)).toHaveAccessibleName("Done, 1");
    expect(chip(/^All/)).toHaveAttribute("aria-pressed", "true");

    const user = userEvent.setup();
    await user.click(chip(/^Done/));
    expect(chip(/^Done/)).toHaveAttribute("aria-pressed", "true");
    expect(chip(/^Done/)).toHaveClass("bg-brand-soft", "text-brand-text");
    expect(labels()).toEqual(["beta"]);
    expect(titles("beta")).toEqual(["Shipped"]);
    expect(within(nav()).queryByRole("region", { name: "Needs you" })).toBeNull();
    expect(within(nav()).queryByRole("region", { name: "Active" })).toBeNull();

    // Active keeps the filter's rows, and their folders keep them too; folders left empty drop.
    await user.click(chip(/^Working/));
    expect(activeTitles()).toEqual(["Busy"]);
    expect(labels()).toEqual(["alpha"]);
    expect(titles("alpha")).toEqual(["Busy"]);
    // Counted once each, listed twice or not.
    expect(chip(/^Working/)).toHaveAccessibleName("Working, 1");
    expect(chip(/^All/)).toHaveAccessibleName("All, 6");

    await user.click(chip(/^Needs you/));
    expect(needsTitles()).toEqual(expect.arrayContaining(["Asks", "Broke"]));
    expect(labels()).toEqual(["alpha", "beta"]);
    expect(titles("alpha")).toEqual(["Asks"]);
    expect(titles("beta")).toEqual(["Broke"]);

    // Tapping the selected chip returns to All.
    await user.click(chip(/^Needs you/));
    expect(chip(/^All/)).toHaveAttribute("aria-pressed", "true");
    expect(labels()).toEqual(["alpha", "beta", "gamma"]);
  });

  it("says No matches. when the filter leaves no rows", async () => {
    await renderSidebar();
    baseline([], [session({ file: "f", name: "Past" })]);
    await waitFor(() => expect(titles("project")).toEqual(["Past"]));
    expect(within(nav()).queryByText("No matches.")).toBeNull();
    await userEvent.setup().click(chip(/^Working/));
    expect(within(nav()).getByText("No matches.")).toBeInTheDocument();
    expect(within(nav()).queryByRole("list", { name: "Folders" })).toBeNull();
  });

  it("keeps group labels static while a filter applies, storing nothing", async () => {
    const { calls } = await renderSidebar();
    baseline(
      [
        makeAgent({
          id: "a",
          cwd: "/home/me/alpha",
          sessionName: "Fix the login",
          attention: "finished",
          status: "exited",
        }),
      ],
      [],
      {},
      { collapsed: ["/home/me/alpha"] },
    );
    await waitFor(() => expect(labels()).toEqual(["alpha"]));
    const user = userEvent.setup();
    await user.click(chip(/^Done/));
    // Open, its label no collapse toggle; a click on it stores nothing.
    expect(titles("alpha")).toEqual(["Fix the login"]);
    expect(folder("alpha").querySelector("[aria-expanded]")).toBeNull();
    await user.click(within(folder("alpha")).getByText("alpha"));
    expect(patches(calls)).toEqual([]);
  });

  it("re-renders only the rows whose time changes on the minute tick", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      await renderSidebar();
      baseline(
        [makeAgent({ id: "a1", sessionName: "Fresh", sessionFile: "f", status: "exited" })],
        [
          session({ file: "f", lastPromptAt: recent(1) }),
          session({ file: "old", name: "Old notes", lastPromptAt: recent(60 * 24 * 3) }),
        ],
      );
      await waitFor(() => expect(titles("project")).toEqual(["Fresh", "Old notes"]));
      rowRenders.count = 0;
      act(() => vi.advanceTimersByTime(RELATIVE_TIME_TICK_MS));
      await waitFor(() =>
        expect(within(row("project", "Fresh")).getByText("2m ago")).toBeInTheDocument(),
      );
      expect(rowRenders.count).toBe(1);
    } finally {
      vi.useRealTimers();
    }
  });

  it("shows Loading… until the baseline, then No conversations yet. without groups", async () => {
    await renderSidebar();
    expect(within(nav()).getByText("Loading…")).toBeInTheDocument();
    baseline([]);
    expect(await within(nav()).findByText("No conversations yet.")).toBeInTheDocument();
  });

  it("marks a collapsed folder with the most urgent status of the conversations it lists", async () => {
    await renderSidebar();
    baseline(
      [
        makeAgent({ id: "w", cwd: "/home/me/alpha", isStreaming: true }),
        makeAgent({ id: "i", cwd: "/home/me/alpha", attention: "input" }),
        makeAgent({ id: "d", cwd: "/home/me/beta", attention: "finished", status: "exited" }),
        makeAgent({ id: "x", cwd: "/home/me/gamma", status: "exited" }),
      ],
      [],
      {},
      { collapsed: ["/home/me/alpha", "/home/me/beta", "/home/me/gamma"] },
    );
    await waitFor(() => expect(labels()).toHaveLength(3));
    // Its rows under Active and Needs you are behind the collapsed label too.
    expect(marks("alpha")).toEqual(["Working", "Needs input"]);
    expect(marks("beta")).toEqual(["Finished"]);
    expect(marks("gamma")).toEqual([]);
    expect(rows("beta")).toEqual([]);
  });

  it("refreshes the rows' times every minute", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      await renderSidebar();
      baseline(
        [makeAgent({ id: "a1", sessionName: "Running", sessionFile: "f" })],
        [session({ file: "f", lastPromptAt: recent(1) })],
      );
      await waitFor(() =>
        expect(within(activeRow("Running")).getByText("1m ago")).toBeInTheDocument(),
      );
      act(() => vi.advanceTimersByTime(RELATIVE_TIME_TICK_MS));
      await waitFor(() =>
        expect(within(activeRow("Running")).getByText("2m ago")).toBeInTheDocument(),
      );
    } finally {
      vi.useRealTimers();
    }
  });

  it("keeps one-line rows with Compact density", async () => {
    useUiPrefs.setState({ density: "compact" });
    try {
      await renderSidebar();
      baseline([makeAgent({ id: "a1", sessionName: "Running" })]);
      await waitFor(() => expect(activeTitles()).toEqual(["Running"]));
      expect(activeRow("Running").firstElementChild).toHaveClass("min-h-(--row-1)");
      expect(activeRow("Running")).toHaveTextContent(/^Running/);
    } finally {
      useUiPrefs.setState({ density: "balanced" });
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
    await userEvent
      .setup()
      .click(await waitFor(() => activeRow("Two").firstElementChild as HTMLElement));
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
    baseline([
      makeAgent({ id: "d", sessionName: "Shipped", attention: "finished", status: "exited" }),
    ]);
    const user = userEvent.setup();
    await waitFor(() => expect(titles("project")).toEqual(["Shipped"]));
    expect(open("project")).toHaveAttribute("aria-expanded", "true");
    // Expanded, the rows carry their own marks.
    expect(marks("project")).toEqual([]);
    await user.click(open("project"));
    await waitFor(() => expect(rows("project")).toEqual([]));
    expect(patches(calls)).toEqual([{ collapsed: { "/home/me/project": true } }]);
    expect(marks("project")).toEqual(["Finished"]);
    await user.click(open("project"));
    await waitFor(() => expect(titles("project")).toEqual(["Shipped"]));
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
    expect(activeRow("Live").firstElementChild).toHaveAttribute("href", "/agents/live");
    expect(opener("gone", "Live")).toHaveAttribute("href", "/agents/live");
    expect(opener("gone", "Past")).toBeDisabled();
    expect(
      within(row("gone", "Past")).getByRole("button", { name: "Delete Past (gone)" }),
    ).toBeEnabled();
  });

  it("highlight the open conversation's row under Active and in its folder", async () => {
    await renderSidebar("/agents/a1");
    baseline([
      makeAgent({ id: "a1", cwd: "/home/me/alpha", sessionName: "A one" }),
      makeAgent({ id: "a2", cwd: "/home/me/alpha", sessionName: "A two" }),
    ]);
    await waitFor(() =>
      expect(activeRow("A one").firstElementChild).toHaveAttribute("aria-current", "page"),
    );
    expect(activeRow("A one").className).toMatch(/var\(--brand\)/);
    expect(activeRow("A two").firstElementChild).not.toHaveAttribute("aria-current");
    expect(opener("alpha", "A one")).toHaveAttribute("aria-current", "page");
    expect(row("alpha", "A one").className).toMatch(/var\(--brand\)/);
    expect(opener("alpha", "A two")).not.toHaveAttribute("aria-current");
  });

  it("highlight the open conversation's row, and a collapsed folder's header holding it", async () => {
    await renderSidebar("/agents/a1");
    baseline([
      makeAgent({ id: "a1", cwd: "/home/me/alpha", sessionName: "A one", status: "exited" }),
      makeAgent({ id: "a2", cwd: "/home/me/alpha", sessionName: "A two", status: "exited" }),
      makeAgent({ id: "b1", cwd: "/home/me/beta", sessionName: "B one", status: "exited" }),
    ]);
    await waitFor(() => expect(opener("alpha", "A one")).toHaveAttribute("aria-current", "page"));
    // An accent tint, apart from the hover's neutral one.
    expect(row("alpha", "A one").className).toMatch(/var\(--brand\)/);
    expect(row("alpha", "A two")).toHaveClass("hover:bg-chip");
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
    await waitFor(() => expect(activeTitles()).toEqual(["Open"]));
    await waitFor(() =>
      expect(patches(calls)).toEqual([{ collapsed: { "/home/me/project": false } }]),
    );
  });
});

describe("Sidebar selection", () => {
  it("starts a conversation in a folder without any, then shows it", async () => {
    const { router, calls } = await renderSidebar("/", (call) =>
      call.url === "/api/agents" && call.method === "POST"
        ? [201, { agent: makeAgent({ id: "n1", cwd: `${R}/main`, status: "starting" }) }]
        : undefined,
    );
    // A pinned repo with no conversations: its label, with "+" for its main checkout.
    baseline([], [], {}, { pinned: [R], mains: { [R]: `${R}/main` } });
    await userEvent.setup().click(
      await waitFor(() =>
        within(folder("pi-code")).getByRole("button", {
          name: "New conversation in pi-code/main",
        }),
      ),
    );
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

  it("selecting the current folder's checkout row changes nothing", async () => {
    const { router, calls } = await renderSidebar("/agents/a1");
    baseline([
      makeAgent({ id: "a1", cwd: `${R}/alpha`, layout: layout("worktree") }),
      makeAgent({ id: "b1", cwd: `${R}/beta`, layout: layout("worktree") }),
      makeAgent({ id: "a2", cwd: `${R}/alpha`, layout: layout("worktree"), startedAt: recent(0) }),
    ]);
    await waitFor(() => expect(labels()).toContain("alpha"));
    // The conversation's row is the current one, not its checkout's.
    expect(open("alpha")).not.toHaveAttribute("aria-current");
    expect(
      within(active())
        .getAllByTestId("sidebar-row")
        .map((r) => r.firstElementChild?.getAttribute("aria-current")),
    ).toContain("page");
    // a2 is alpha's latest-active conversation, but alpha is already on screen.
    await userEvent.setup().click(open("alpha"));
    expect(router.state.location.pathname).toBe("/agents/a1");
    expect(calls.filter((c) => c.method === "POST" && !c.url.endsWith("/ack"))).toEqual([]);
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
          attention: "finished",
          status: "exited",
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
  it("nests the checkouts under a repo's label, each over its conversations", async () => {
    await renderSidebar();
    layoutBaseline();
    await waitFor(() => expect(labels()).toContain("old-spike"));
    // Checkouts by their latest prompt; the never-prompted worktree last.
    expect(labels()).toEqual(["pi-code", "main", "old-spike", "worktree-support", "dotfiles"]);
    // A branch shows beside a checkout with a live agent only.
    expect(within(folder("main")).getAllByText("main")).toHaveLength(1);
    expect(within(folder("worktree-support")).getByText("wt")).toBeVisible();
    expect(within(folder("old-spike")).getByText("missing")).toBeVisible();
    // The legacy container's conversations sit under the repo's label, before its checkouts.
    expect(titles("pi-code")[0]).toBe("Notes on the layout");
    expect(titles("main")).toEqual(["Release checklist"]);
    expect(titles("old-spike")).toEqual(["Try the thing"]);
    // A live agent's row is under Active, labelled with the repo, and under its checkout too.
    expect(activeRow("Design worktrees")).toHaveTextContent("wt · pi-code");
    expect(titles("worktree-support")).toEqual(["Design worktrees"]);
    expect(row("worktree-support", "Design worktrees")).not.toHaveTextContent("· pi-code");
    // Expanded, the rows carry the marks.
    expect(marks("pi-code")).toEqual([]);
    expect(
      within(activeRow("Design worktrees")).getByRole("img", { name: "Working" }),
    ).toBeVisible();
  });

  it("keeps a repo's checkout rows while a filter leaves only its main's conversations", async () => {
    await renderSidebar();
    layoutBaseline();
    await waitFor(() => expect(labels()).toContain("old-spike"));
    await userEvent.setup().click(chip(/^Done/));
    expect(labels()).toEqual(["pi-code", "main"]);
    expect(titles("main")).toEqual(["Release checklist"]);
    // The repo's label keeps its nested form: no branch or "+" of main's.
    expect(within(folder("pi-code")).queryByText("main")).toBeNull();
    expect(
      within(folder("pi-code")).queryByRole("button", { name: "New conversation in pi-code/main" }),
    ).toBeNull();
    expect(
      within(folder("main")).getByRole("button", { name: "New conversation in pi-code/main" }),
    ).toBeInTheDocument();
  });

  it("offers Pin and New worktree on repos, + and Remove worktree on checkouts", async () => {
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
    // Main: its select button and "+"; a missing worktree has no "+".
    expect(
      within(folder("main"))
        .getAllByRole("button")
        .map((b) => b.getAttribute("aria-label") ?? b.textContent),
    ).toEqual(["main", "New conversation in pi-code/main"]);
    expect(
      within(folder("old-spike")).queryByRole("button", { name: /^New conversation/ }),
    ).toBeNull();
    // A plain folder: its toggle and "+".
    expect(within(folder("dotfiles")).queryAllByRole("button")).toHaveLength(2);
    expect(
      within(folder("dotfiles")).getByRole("button", { name: "New conversation in dotfiles" }),
    ).toBeVisible();
  });

  it("collapses repo labels from their title; checkouts don't", async () => {
    const { calls } = await renderSidebar();
    layoutBaseline();
    await waitFor(() => expect(labels()).toContain("old-spike"));
    for (const label of ["main", "worktree-support"]) {
      expect(open(label)).not.toHaveAttribute("aria-expanded");
    }
    expect(open("pi-code")).toHaveAttribute("aria-expanded", "true");
    await userEvent.setup().click(open("pi-code"));
    await waitFor(() => expect(labels()).toEqual(["pi-code", "dotfiles"]));
    expect(patches(calls)).toEqual([{ collapsed: { [R]: true } }]);
    // Collapsed, it shows the marks of every folder's listed rows.
    expect(marks("pi-code")).toEqual(["Working", "Finished"]);
  });

  it("spins a collapsed label while a restart runs in one of its hidden checkouts", async () => {
    const wt = `${R}/worktree-support`;
    await renderSidebar("/", (call) =>
      call.url === "/api/agents/x/restart"
        ? [200, { agent: makeAgent({ id: "x", cwd: wt, status: "starting" }) }]
        : undefined,
    );
    baseline(
      [
        makeAgent({
          id: "x",
          cwd: wt,
          sessionName: "Crashed",
          status: "exited",
          attention: "failed",
          layout: layout("worktree"),
        }),
      ],
      [session({ file: "mf", cwd: `${R}/main`, layout: layout("main") })],
      {},
      { collapsed: [R] },
    );
    await waitFor(() => expect(labels()).toEqual(["pi-code"]));
    expect(marks("pi-code")).toEqual(["Failed"]);
    const held = holdFetch((input) => String(input).includes("/restart"));
    const crashed = within(needsYou()).getAllByTestId("sidebar-row")[0] as HTMLElement;
    await userEvent.setup().click(crashed.firstElementChild as HTMLElement);
    await waitFor(() => expect(marks("pi-code")[0]).toBe("Working"));
    held[0]?.();
  });

  it("lists a checkout's row needing the user under Needs you and under the checkout", async () => {
    await renderSidebar();
    baseline(
      [
        makeAgent({
          id: "x",
          cwd: `${R}/worktree-support`,
          sessionName: "Crashed",
          attention: "failed",
          layout: layout("worktree"),
        }),
      ],
      [session({ file: "mf", cwd: `${R}/main`, layout: layout("main") })],
    );
    await waitFor(() => expect(needsTitles()).toEqual(["Crashed"]));
    expect(titles("worktree-support")).toEqual(["Crashed"]);
    expect(within(nav()).queryByRole("region", { name: "Active" })).toBeNull();
    expect(chip(/^Needs you/)).toHaveAccessibleName("Needs you, 1");
    await userEvent.setup().click(chip(/^Needs you/));
    expect(needsTitles()).toEqual(["Crashed"]);
    expect(labels()).toEqual(["pi-code", "worktree-support"]);
    expect(titles("worktree-support")).toEqual(["Crashed"]);
    expect(chip(/^Needs you/)).toHaveAccessibleName("Needs you, 1");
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

  it("resumes a legacy container conversation from its row", async () => {
    const { router, calls } = await renderSidebar("/", (call) =>
      call.url === "/api/agents" && call.method === "POST"
        ? [201, { agent: makeAgent({ id: "legacy", cwd: R, status: "starting" }) }]
        : undefined,
    );
    layoutBaseline();
    await waitFor(() => expect(labels()).toContain("old-spike"));
    await userEvent.setup().click(opener("pi-code", "Notes on the layout"));
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/legacy"));
    expect(calls.find((c) => c.url === "/api/agents")?.body).toEqual({ sessionFile: "c1" });
  });

  it("marks a checkout current on its folder screen", async () => {
    await renderSidebar(`/folder?cwd=${encodeURIComponent(`${R}/worktree-support`)}`);
    layoutBaseline();
    await waitFor(() => expect(open("worktree-support")).toHaveAttribute("aria-current", "page"));
    expect(open("main")).not.toHaveAttribute("aria-current");
  });

  it("highlights the label of a collapsed repo holding the current conversation, else its row", async () => {
    await renderSidebar("/agents/main-agent");
    layoutBaseline();
    await waitFor(() =>
      expect(opener("main", "Release checklist")).toHaveAttribute("aria-current", "page"),
    );
    expect(open("pi-code")).not.toHaveAttribute("aria-current");
    await userEvent.setup().click(open("pi-code"));
    await waitFor(() => expect(open("pi-code")).toHaveAttribute("aria-current", "page"));
  });

  it("lists a repo without linked worktrees' main conversations under its label, a main row while it has legacy ones", async () => {
    await renderSidebar();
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
    expect(titles("main")).toEqual(["Atlas"]);
    expect(activeTitles()).toEqual(["Atlas"]);

    // Its legacy conversation deleted: no main row, the repo's label takes main's branch and "+".
    act(() => FakeEventSource.latest().send({ type: "catalog", sessions: [] }));
    await waitFor(() => expect(labels()).toEqual(["atlas"]));
    expect(activeTitles()).toEqual(["Atlas"]);
    expect(titles("atlas")).toEqual(["Atlas"]);
    expect(within(folder("atlas")).getByText("trunk")).toBeVisible();
    expect(within(folder("atlas")).getByRole("button", { name: "Pin atlas" })).toBeVisible();
    expect(
      within(folder("atlas")).getByRole("button", { name: "New worktree in atlas" }),
    ).toBeVisible();
    expect(
      within(folder("atlas")).getByRole("button", { name: "New conversation in atlas/main" }),
    ).toBeVisible();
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
  it("shows the stream's connection with a neutral dot, the sidebar's actions and Settings", async () => {
    const { router } = await renderSidebar();
    const connection = within(nav()).getByTestId("connection");
    expect(connection).toHaveAttribute("role", "status");
    baseline([makeAgent({ id: "a1" })]);
    await waitFor(() => expect(connection).toHaveAttribute("data-state", "live"));
    expect(connection.firstElementChild).toHaveClass("bg-muted-foreground");
    expect(connection.firstElementChild).not.toHaveClass("bg-status-online");
    expect(within(connection).getByText("Connected")).toHaveClass("sr-only");
    expect(nav()).toHaveTextContent("1 agent running");
    act(() => FakeEventSource.latest().drop());
    await waitFor(() => expect(connection).toHaveAttribute("data-state", "reconnecting"));

    expect(within(nav()).getByRole("button", { name: "Toggle sidebar" })).toBeInTheDocument();
    expect(within(nav()).getByRole("button", { name: "Keyboard shortcuts" })).toBeInTheDocument();
    await userEvent.setup().click(within(nav()).getByRole("link", { name: "Settings" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/settings"));
  });
});
