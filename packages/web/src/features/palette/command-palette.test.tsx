import type { SessionSummary } from "@pi-code/protocol";
import { createMemoryHistory } from "@tanstack/react-router";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "@/App";
import { APP_QUERY } from "@/features/keyboard/keymap";
import { createQueryClient } from "@/lib/query-client";
import { DESKTOP_QUERY } from "@/lib/use-media-query";
import { createAppRouter } from "@/router";
import { stubMatchMedia } from "@/test/dom-stubs";
import { sendFrame } from "@/test/fake-event-source";
import { makeAgent, makeSnapshot } from "@/test/fixtures";
import { type FetchCall, stubFetch } from "@/test/render";
import { stubUserAgent, USER_AGENTS } from "@/test/user-agents";

const recent = (minutesAgo: number) => new Date(Date.now() - minutesAgo * 60_000).toISOString();

const alpha = makeAgent({
  id: "a1",
  cwd: "/home/me/alpha",
  sessionName: "Fix the login",
  startedAt: recent(10),
});
const beta = makeAgent({
  id: "a2",
  cwd: "/home/me/beta",
  sessionName: "Release notes",
  startedAt: recent(20),
});
const past: SessionSummary = {
  file: "/s/past.jsonl",
  id: "past",
  cwd: "/home/me/beta",
  name: "Login page copy",
  createdAt: recent(60),
  updatedAt: recent(60),
  lastPromptAt: recent(30),
};

let calls: FetchCall[] = [];

function renderApp({ desktop = true, app = false, sessions = [past], resumes = true } = {}) {
  stubMatchMedia((query) => (desktop && query === DESKTOP_QUERY) || (app && query === APP_QUERY));
  const stub = stubFetch((call) => {
    const match = /^\/api\/agents\/(\w+)\/snapshot$/.exec(call.url);
    const agent = [alpha, beta].find((a) => a.id === match?.[1]);
    if (agent) return [200, makeSnapshot({ agent })];
    if (call.url === "/api/agents" && call.method === "POST") {
      if (!resumes) return new Promise<undefined>(() => {});
      return [201, { agent: makeAgent({ id: "a3", cwd: past.cwd, sessionFile: past.file }) }];
    }
    if (call.url === "/api/projects") return [200, { projects: [] }];
    if (call.url === "/api/fs/dirs") return [200, { dirs: [] }];
    if (call.url === "/api/sessions") return [200, { sessions: [] }];
    return undefined;
  });
  calls = stub.calls;
  const router = createAppRouter({ history: createMemoryHistory({ initialEntries: ["/"] }) });
  render(<App router={router} queryClient={createQueryClient()} />);
  sendFrame({
    type: "baseline",
    agents: [alpha, beta],
    sessions,
    branches: {},
    sidebar: { pinned: [], collapsed: [], mains: {} },
    prs: {},
  });
  return router;
}

const press = (init: KeyboardEventInit) =>
  fireEvent.keyDown(document.activeElement ?? document.body, init);
/** The palette's key in a tab with an Apple user agent. */
const chord = () => press({ key: "P", code: "KeyP", metaKey: true, shiftKey: true });
const palette = () => screen.queryByRole("dialog", { name: "Search or jump" });
const input = () => screen.getByRole("combobox", { name: "Search or jump" });
const group = (name: string) =>
  within(palette() as HTMLElement).queryByRole("group", { name }) ?? undefined;
const options = (name: string) =>
  within(group(name) ?? document.createElement("div"))
    .queryAllByRole("option")
    .map((option) => option.textContent);
const option = (name: RegExp) => within(palette() as HTMLElement).getByRole("option", { name });

async function openPalette() {
  chord();
  return screen.findByRole("dialog", { name: "Search or jump" });
}

beforeEach(() => {
  stubUserAgent(USER_AGENTS.macChrome);
  // jsdom lacks it; cmdk scrolls its selected item into view.
  Element.prototype.scrollIntoView = () => {};
});

afterEach(() => {
  vi.unstubAllGlobals();
  delete (Element.prototype as Partial<Element>).scrollIntoView;
});

describe("the command palette", () => {
  it("opens on its key, with the recent conversations then the commands", async () => {
    renderApp();
    await screen.findByRole("navigation", { name: "Conversations" });
    await openPalette();
    await waitFor(() => expect(options("Conversations")).toHaveLength(3));
    expect(options("Conversations")).toEqual([
      expect.stringMatching(/^Fix the login.*alpha10m ago$/),
      expect.stringMatching(/^Release notes.*beta20m ago$/),
      expect.stringMatching(/^Login page copy.*beta30m ago$/),
    ]);
    expect(group("Folders")).toBeUndefined();
    expect(options("Commands")).toEqual([
      "New conversation⌘KC",
      "Previous conversation⌘K[",
      "Next conversation⌘K]",
      "Toggle sidebar⌘B",
      "Keyboard shortcuts⌘KH",
    ]);
    expect(input()).toHaveFocus();
    expect(input()).toHaveValue("");
  });

  it("filters as you type: conversations, folders and commands", async () => {
    renderApp();
    await screen.findByRole("navigation", { name: "Conversations" });
    await openPalette();
    const user = userEvent.setup();
    await user.type(input(), "login");
    expect(options("Conversations")).toEqual([
      expect.stringMatching(/^Fix the login/),
      expect.stringMatching(/^Login page copy/),
    ]);
    expect(group("Folders")).toBeUndefined();
    expect(group("Commands")).toBeUndefined();
    await user.clear(input());
    await user.type(input(), "beta");
    // The folder's conversations by their folder, and the folder itself.
    expect(options("Conversations")).toEqual([
      expect.stringMatching(/^Release notes/),
      expect.stringMatching(/^Login page copy/),
    ]);
    expect(options("Folders")).toEqual(["beta"]);
    await user.clear(input());
    await user.type(input(), "sidebar");
    expect(group("Conversations")).toBeUndefined();
    expect(options("Commands")).toEqual(["Toggle sidebar⌘B"]);
    await user.type(input(), " zzz");
    expect(within(palette() as HTMLElement).getByText("No matches.")).toBeInTheDocument();
  });

  it("opens a conversation by its kind, closing", async () => {
    const router = renderApp();
    await screen.findByRole("navigation", { name: "Conversations" });
    await openPalette();
    const user = userEvent.setup();
    await user.click(await screen.findByRole("option", { name: /Release notes/ }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/a2"));
    expect(palette()).toBeNull();

    // A past session resumes.
    await openPalette();
    await user.type(input(), "page copy");
    await user.keyboard("{Enter}");
    await waitFor(() =>
      expect(calls.some((c) => c.method === "POST" && c.url === "/api/agents")).toBe(true),
    );
    expect(calls.find((c) => c.method === "POST" && c.url === "/api/agents")?.body).toEqual({
      sessionFile: past.file,
    });
    expect(palette()).toBeNull();
  });

  it("selects a folder as the sidebar does, opening its latest conversation", async () => {
    const router = renderApp();
    await screen.findByRole("navigation", { name: "Conversations" });
    await openPalette();
    const user = userEvent.setup();
    await user.type(input(), "alph");
    await user.click(option(/^alpha$/));
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/a1"));
    expect(palette()).toBeNull();
  });

  it("disables a conversation that can't open, and every item but commands while one opens", async () => {
    const gone: SessionSummary = {
      ...past,
      file: "/s/gone.jsonl",
      id: "gone",
      cwd: "/home/me/gone",
      name: "Gone notes",
      missing: true,
    };
    const router = renderApp({ sessions: [past, gone], resumes: false });
    await screen.findByRole("navigation", { name: "Conversations" });
    await openPalette();
    const user = userEvent.setup();
    await user.type(input(), "gone");
    expect(option(/Gone notes/)).toHaveAttribute("aria-disabled", "true");
    await user.click(option(/Gone notes/));
    expect(palette()).not.toBeNull();

    // A resume runs until the end of the test.
    await user.clear(input());
    await user.type(input(), "page copy");
    await user.keyboard("{Enter}");
    await waitFor(() => expect(palette()).toBeNull());
    await openPalette();
    await user.type(input(), "alph");
    expect(option(/^alpha$/)).toHaveAttribute("aria-disabled", "true");
    await user.click(option(/^alpha$/));
    expect(palette()).not.toBeNull();
    expect(router.state.location.pathname).toBe("/");
    await user.clear(input());
    await user.type(input(), "release");
    expect(option(/Release notes/)).toHaveAttribute("aria-disabled", "true");
    await user.click(option(/Release notes/));
    expect(palette()).not.toBeNull();
    expect(router.state.location.pathname).toBe("/");
    expect(calls.filter((c) => c.method === "POST" && c.url === "/api/agents")).toHaveLength(1);
  });

  it("runs a command as its key does, closing first", async () => {
    renderApp();
    await screen.findByRole("navigation", { name: "Conversations" });
    await openPalette();
    const user = userEvent.setup();
    await user.click(option(/^Keyboard shortcuts/));
    expect(await screen.findByRole("dialog", { name: "Keyboard shortcuts" })).toBeInTheDocument();
    expect(palette()).toBeNull();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

    await openPalette();
    await user.click(option(/^New conversation/));
    expect(await screen.findByTestId("project-picker")).toBeInTheDocument();
    expect(palette()).toBeNull();
  });

  it("closes on Escape with a query, and opens again empty", async () => {
    renderApp();
    await screen.findByRole("navigation", { name: "Conversations" });
    await openPalette();
    const user = userEvent.setup();
    await user.type(input(), "login");
    await user.keyboard("{ArrowDown}");
    await user.keyboard("{Escape}");
    await waitFor(() => expect(palette()).toBeNull());
    await openPalette();
    expect(input()).toHaveValue("");
    // With nothing matching too.
    await user.type(input(), "zzz");
    await user.keyboard("{Escape}");
    await waitFor(() => expect(palette()).toBeNull());
  });

  it("closes on Escape while a leader waits", async () => {
    renderApp();
    await screen.findByRole("navigation", { name: "Conversations" });
    await openPalette();
    press({ key: "k", code: "KeyK", metaKey: true });
    // The palette hides the rest of the page from queries: this is the pill.
    const pill = screen.getByRole("status");
    expect(pill).toHaveTextContent("⌘K … Esc to cancel");
    press({ key: "Escape", code: "Escape" });
    await waitFor(() => expect(palette()).toBeNull());
    expect(pill).not.toBeInTheDocument();
  });

  it("closes on its key, ⌘P in the app window", async () => {
    renderApp({ app: true });
    await screen.findByRole("navigation", { name: "Conversations" });
    const cmdP = { key: "p", code: "KeyP", metaKey: true };
    press(cmdP);
    await screen.findByRole("dialog", { name: "Search or jump" });
    expect(press(cmdP)).toBe(false);
    await waitFor(() => expect(palette()).toBeNull());
  });

  it("opens and closes on ⌘K P", async () => {
    renderApp();
    await screen.findByRole("navigation", { name: "Conversations" });
    const leader = { key: "k", code: "KeyK", metaKey: true };
    press(leader);
    press({ key: "p", code: "KeyP" });
    await screen.findByRole("dialog", { name: "Search or jump" });
    press(leader);
    expect(press({ key: "p", code: "KeyP" })).toBe(false);
    await waitFor(() => expect(palette()).toBeNull());
    // No pill: the sidebar's connection is the one status left.
    expect(screen.getByRole("status")).toHaveTextContent("Connected");
  });

  it("opens from the sidebar's search button", async () => {
    renderApp();
    const nav = await screen.findByRole("navigation", { name: "Conversations" });
    const button = within(nav).getByRole("button", { name: "Search" });
    expect(button).toHaveAttribute("title", "Search (⇧⌘P)");
    await userEvent.setup().click(button);
    expect(await screen.findByRole("dialog", { name: "Search or jump" })).toBeInTheDocument();
  });

  it("works by key on phones, without the commands that aren't registered", async () => {
    renderApp({ desktop: false });
    await screen.findByRole("heading", { name: "Inbox" });
    await openPalette();
    await waitFor(() => expect(options("Conversations")).toHaveLength(3));
    expect(options("Commands")).not.toContain("Toggle sidebar⌘B");
    expect(options("Commands")).toContain("New conversation⌘KC");
  });
});
