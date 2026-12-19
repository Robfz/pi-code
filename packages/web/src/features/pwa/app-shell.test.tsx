import type { AgentInfo } from "@pi-code/protocol";
import { createMemoryHistory } from "@tanstack/react-router";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "@/App";
import { ROOMY_QUERY } from "@/features/desktop/desktop-layout";
import { useReviewStore } from "@/features/review/review-state";
import { createQueryClient } from "@/lib/query-client";
import { DESKTOP_QUERY } from "@/lib/use-media-query";
import { createAppRouter } from "@/router";
import { stubMatchMedia } from "@/test/dom-stubs";
import { sendBaseline } from "@/test/fake-event-source";
import { makeAgent, makeSnapshot } from "@/test/fixtures";
import { stubFetch } from "@/test/render";
import { stubUserAgent, USER_AGENTS } from "@/test/user-agents";

const alpha = makeAgent({ id: "a1", cwd: "/home/me/alpha", sessionName: "Alpha work" });
const beta = makeAgent({ id: "a2", cwd: "/home/me/beta", sessionName: "Beta work" });

function renderApp(
  path: string,
  {
    desktop,
    roomy = false,
    agents = [alpha, beta],
  }: { desktop: boolean; roomy?: boolean; agents?: AgentInfo[] },
) {
  stubMatchMedia(
    (query) => desktop && (query === DESKTOP_QUERY || (roomy && query === ROOMY_QUERY)),
  );
  stubFetch((call) => {
    const match = /^\/api\/agents\/(a\d)\/snapshot$/.exec(call.url);
    const agent = agents.find((a) => a.id === match?.[1]);
    if (agent) return [200, makeSnapshot({ agent })];
    if (/^\/api\/agents\/a\d\/git\/diff$/.test(call.url)) return [200, { files: [] }];
    return undefined;
  });
  const router = createAppRouter({ history: createMemoryHistory({ initialEntries: [path] }) });
  render(<App router={router} queryClient={createQueryClient()} />);
  return router;
}

const sidebar = () => screen.queryByRole("navigation", { name: "Conversations" });
const toggle = () => screen.getByRole("button", { name: "Toggle sidebar" });
/** The sidebar's link to a live conversation titled `title`. */
const conversationLink = (container: HTMLElement, title: RegExp) =>
  within(container).findByRole("link", { name: title });

/** A keydown on the focused element; whether it went through (wasn't `preventDefault`ed). */
const press = (init: KeyboardEventInit) =>
  fireEvent.keyDown(document.activeElement ?? document.body, init);
const leaderB = () => {
  press({ key: "k", code: "KeyK", metaKey: true });
  return press({ key: "b", code: "KeyB" });
};
const cmdB = () => press({ key: "b", code: "KeyB", metaKey: true });

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("desktop shell (≥1024px)", () => {
  it("docks the sidebar on load and shows the pick-a-conversation screen at /", async () => {
    renderApp("/", { desktop: true });
    expect(
      await screen.findByRole("heading", { name: "Pick a conversation or start a new one" }),
    ).toBeInTheDocument();
    expect(sidebar()).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Pi Code" })).toBeNull();
    const main = screen.getByRole("heading", { name: /Pick a conversation/ }).parentElement;
    await userEvent
      .setup()
      .click(within(main as HTMLElement).getByRole("button", { name: "New conversation" }));
    expect(await screen.findByTestId("project-picker")).toBeInTheDocument();
  });

  it("opens the project picker at /?new and strips the param", async () => {
    const router = renderApp("/?new=1", { desktop: true });
    expect(await screen.findByTestId("project-picker")).toBeInTheDocument();
    await waitFor(() => expect(router.state.location.searchStr).toBe(""));
    expect(router.state.location.pathname).toBe("/");
    // Replaced, not pushed: Back doesn't reopen the picker.
    expect(router.history.length).toBe(1);
    expect(
      screen.getByRole("heading", { name: /Pick a conversation/, hidden: true }),
    ).toBeInTheDocument();
  });

  it("opens the project picker when /?new is pushed onto an open /", async () => {
    const router = renderApp("/", { desktop: true });
    await screen.findByRole("heading", { name: /Pick a conversation/ });
    expect(screen.queryByTestId("project-picker")).toBeNull();
    act(() => router.history.push("/?new=1"));
    expect(await screen.findByTestId("project-picker")).toBeInTheDocument();
    await waitFor(() => expect(router.state.location.searchStr).toBe(""));
  });

  it("toggles the sidebar on a conversation route; the header has no back chevron", async () => {
    renderApp("/agents/a1", { desktop: true });
    const header = (await screen.findByRole("heading", { name: "Alpha work" })).closest("header");
    expect(header).not.toBeNull();
    expect(within(header as HTMLElement).queryByRole("link", { name: "Home" })).toBeNull();
    expect(
      within(header as HTMLElement).queryByRole("button", { name: "Conversations" }),
    ).toBeNull();

    const user = userEvent.setup();
    await user.click(toggle());
    expect(sidebar()).toBeNull();
    expect(screen.getByRole("heading", { name: "Alpha work" })).toBeInTheDocument();
    await user.click(toggle());
    expect(sidebar()).toBeInTheDocument();
  });

  it("collapses to the strip: Active entries by position, connection, New conversation, Settings", async () => {
    const router = renderApp("/agents/a2", { desktop: true });
    sendBaseline([alpha, beta]);
    await screen.findByRole("heading", { name: "Beta work" });
    const user = userEvent.setup();
    await user.click(toggle());
    const aside = document.getElementById("app-sidebar") as HTMLElement;
    const strip = within(aside).getByRole("navigation", { name: "Active conversations" });
    expect(
      within(strip)
        .getAllByRole("link")
        .map((link) => link.getAttribute("aria-label")),
    ).toEqual(["1 Alpha work (alpha), Idle", "2 Beta work (beta), Idle"]);
    expect(within(strip).getByRole("link", { name: /Beta work/ })).toHaveAttribute(
      "aria-current",
      "page",
    );
    expect(within(aside).getByTestId("connection")).toBeInTheDocument();
    expect(within(aside).getByRole("link", { name: "Settings" })).toHaveAttribute(
      "href",
      "/settings",
    );
    await user.click(within(strip).getByRole("link", { name: /Alpha work/ }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/a1"));
    await user.click(within(aside).getByRole("button", { name: "New conversation" }));
    const picker = await screen.findByTestId("project-picker");
    expect(within(picker).getByRole("heading", { name: "New conversation" })).toBeInTheDocument();
  });

  it("sets the panels on the backdrop, the sidebar's and the pane's widths in CSS", async () => {
    renderApp("/agents/a1", { desktop: true });
    await screen.findByRole("heading", { name: "Alpha work" });
    const shell = screen.getByTestId("desktop-shell");
    expect(shell).toHaveClass("bg-canvas-page");
    expect(shell).toHaveStyle({
      "--side-width": "280px",
      "--panel-gap": "8px",
      "--pane-width": "min(640px, (100vw - 296px) / 2)",
    });
    expect(screen.getByTestId("conversation-column")).toHaveClass("rounded-16");
    await userEvent.setup().click(toggle());
    expect(shell).toHaveStyle({ "--side-width": "52px" });
  });

  it("collapses the sidebar while the open pane crowds the main panel, reopening it after", async () => {
    renderApp("/agents/a1", { desktop: true });
    await screen.findByRole("heading", { name: "Alpha work" });
    const user = userEvent.setup();
    const review = () => screen.getByRole("button", { name: /^Review/ });
    await user.click(review());
    await waitFor(() => expect(sidebar()).toBeNull());
    expect(toggle()).toHaveAttribute("aria-expanded", "false");
    await user.click(review());
    await waitFor(() => expect(sidebar()).toBeInTheDocument());

    // Toggled by the user meanwhile, it stays as left.
    await user.click(review());
    await waitFor(() => expect(sidebar()).toBeNull());
    await user.click(toggle());
    expect(sidebar()).toBeInTheDocument();
    await user.click(review());
    expect(sidebar()).toBeInTheDocument();
    await user.click(review());
    await user.click(toggle());
    await user.click(review());
    await user.click(review());
    expect(sidebar()).toBeNull();
    act(() => useReviewStore.setState({ reviews: {} }));
  });

  it("keeps the sidebar beside the pane in a window wide enough for both", async () => {
    renderApp("/agents/a1", { desktop: true, roomy: true });
    await screen.findByRole("heading", { name: "Alpha work" });
    await userEvent.setup().click(screen.getByRole("button", { name: /^Review/ }));
    expect(await screen.findByRole("complementary", { name: "Review" })).toBeInTheDocument();
    expect(sidebar()).toBeInTheDocument();
    act(() => useReviewStore.setState({ reviews: {} }));
  });

  it("toggles the sidebar on a non-conversation route", async () => {
    renderApp("/settings", { desktop: true });
    expect(await screen.findByRole("heading", { name: "Settings" })).toBeInTheDocument();
    const user = userEvent.setup();
    await user.click(toggle());
    expect(sidebar()).toBeNull();
    await user.click(toggle());
    expect(sidebar()).toBeInTheDocument();
  });

  it("keeps focus on the toggle and reports the sidebar's state", async () => {
    renderApp("/settings", { desktop: true });
    await screen.findByRole("heading", { name: "Settings" });
    expect(toggle()).toHaveAttribute("aria-expanded", "true");
    expect(toggle()).toHaveAttribute("aria-controls", "app-sidebar");
    expect(document.getElementById("app-sidebar")).toContainElement(sidebar());

    const user = userEvent.setup();
    toggle().focus();
    await user.keyboard("{Enter}");
    expect(sidebar()).toBeNull();
    expect(toggle()).toHaveAttribute("aria-expanded", "false");
    expect(toggle()).toHaveFocus();
    await user.keyboard("{Enter}");
    expect(sidebar()).toBeInTheDocument();
    expect(toggle()).toHaveAttribute("aria-expanded", "true");
    expect(toggle()).toHaveFocus();
  });

  it("has the keyboard shortcuts button before the toggle in the docked sidebar's footer only", async () => {
    renderApp("/settings", { desktop: true });
    await screen.findByRole("heading", { name: "Settings" });
    const shortcuts = () => screen.queryByRole("button", { name: "Keyboard shortcuts" });
    expect(shortcuts()).toHaveAttribute("title", "Keyboard shortcuts");
    expect(shortcuts()?.parentElement).toBe(toggle().parentElement);
    expect(shortcuts()?.nextElementSibling).toBe(toggle());

    const user = userEvent.setup();
    await user.click(shortcuts() as HTMLElement);
    expect(await screen.findByRole("dialog", { name: "Keyboard shortcuts" })).toBeInTheDocument();
    await user.keyboard("{Escape}");
    await user.click(toggle());
    expect(shortcuts()).toBeNull();
  });

  describe("sidebar shortcut", () => {
    beforeEach(() => stubUserAgent(USER_AGENTS.macChrome));

    it("hides and shows the sidebar with ⌘K B and ⌘B", async () => {
      renderApp("/settings", { desktop: true });
      await screen.findByRole("heading", { name: "Settings" });
      expect(leaderB()).toBe(false);
      expect(sidebar()).toBeNull();
      expect(toggle()).toHaveAttribute("aria-expanded", "false");
      expect(leaderB()).toBe(false);
      expect(sidebar()).toBeInTheDocument();
      expect(toggle()).toHaveAttribute("aria-expanded", "true");
      expect(cmdB()).toBe(false);
      expect(sidebar()).toBeNull();
      expect(toggle()).toHaveAttribute("aria-expanded", "false");
      expect(cmdB()).toBe(false);
      expect(sidebar()).toBeInTheDocument();
      expect(toggle()).toHaveAttribute("aria-expanded", "true");
    });

    it("leaves focus outside the sidebar where it is", async () => {
      renderApp("/", { desktop: true });
      const main = (await screen.findByRole("heading", { name: /Pick a conversation/ }))
        .parentElement as HTMLElement;
      const newConversation = within(main).getByRole("button", { name: "New conversation" });
      newConversation.focus();
      cmdB();
      expect(sidebar()).toBeNull();
      expect(newConversation).toHaveFocus();
      cmdB();
      expect(sidebar()).toBeInTheDocument();
      expect(newConversation).toHaveFocus();
    });

    it("moves focus inside the sidebar to the toggle", async () => {
      renderApp("/settings", { desktop: true });
      const nav = await screen.findByRole("navigation", { name: "Conversations" });
      within(nav).getByRole("link", { name: "Settings" }).focus();
      cmdB();
      expect(sidebar()).toBeNull();
      expect(toggle()).toHaveFocus();
      cmdB();
      expect(sidebar()).toBeInTheDocument();
      expect(toggle()).toHaveFocus();
    });
  });

  it("has a back chevron on settings, none on sessions", async () => {
    renderApp("/settings", { desktop: true });
    expect(await screen.findByRole("link", { name: "Back" })).toHaveAttribute("href", "/");
    cleanup();
    renderApp("/sessions", { desktop: true });
    expect(await screen.findByRole("heading", { name: "Sessions" })).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "Home" })).toBeNull();
  });

  it("keeps the sidebar across routes and has settings in its footer", async () => {
    const router = renderApp("/", { desktop: true });
    sendBaseline([alpha]);
    const nav = await screen.findByRole("navigation", { name: "Conversations" });
    const user = userEvent.setup();
    await user.click(await conversationLink(nav, /Alpha work/));
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/a1"));
    await user.click(within(nav).getByRole("link", { name: "Settings" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/settings"));
    expect(sidebar()).toBe(nav);
  });

  it("keeps the sidebar usable, and lets Tab leave, while a trust prompt is pending", async () => {
    const untrusted = makeAgent({ ...alpha, status: "awaiting_trust" });
    const router = renderApp("/agents/a1", { desktop: true, agents: [untrusted, beta] });
    sendBaseline([untrusted, beta]);
    const prompt = await screen.findByTestId("trust-sheet");
    // Scoped to the conversation column, not the page.
    const column = screen
      .getByRole("heading", { name: "Alpha work" })
      .closest("header")?.parentElement;
    expect(column).toContainElement(prompt);

    const user = userEvent.setup();
    within(prompt).getByRole("button", { name: "Trust" }).focus();
    await user.tab();
    expect(prompt).not.toContainElement(document.activeElement as HTMLElement);

    const nav = await screen.findByRole("navigation", { name: "Conversations" });
    await user.click(await conversationLink(nav, /Beta work/));
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/a2"));
    expect(await screen.findByRole("heading", { name: "Beta work" })).toBeInTheDocument();
    expect(screen.queryByTestId("trust-sheet")).toBeNull();
  });
});

describe("phone shell (<1024px)", () => {
  it("has no docked sidebar; / is the inbox", async () => {
    renderApp("/", { desktop: false });
    expect(await screen.findByRole("heading", { name: "Inbox" })).toBeInTheDocument();
    expect(sidebar()).toBeNull();
    expect(screen.queryByRole("button", { name: "Toggle sidebar" })).toBeNull();
    expect(screen.getByRole("link", { name: "Settings" })).toHaveAttribute("href", "/settings");
    expect(screen.getByRole("link", { name: "Search" })).toHaveAttribute("href", "/sessions");
  });

  it("opens the project picker at /?new and strips the param", async () => {
    const router = renderApp("/?new=1", { desktop: false });
    expect(await screen.findByTestId("project-picker")).toBeInTheDocument();
    await waitFor(() => expect(router.state.location.searchStr).toBe(""));
    expect(router.state.location.pathname).toBe("/");
    expect(screen.getByRole("heading", { name: "Inbox", hidden: true })).toBeInTheDocument();
  });

  it("has no sidebar toggle or keyboard shortcuts button on other routes", async () => {
    renderApp("/settings", { desktop: false });
    expect(await screen.findByRole("heading", { name: "Settings" })).toBeInTheDocument();
    expect(sidebar()).toBeNull();
    expect(screen.queryByRole("button", { name: /sidebar/ })).toBeNull();
    expect(screen.queryByRole("button", { name: "Keyboard shortcuts" })).toBeNull();
  });

  it("has no sidebar shortcut", async () => {
    stubUserAgent(USER_AGENTS.macChrome);
    renderApp("/settings", { desktop: false });
    await screen.findByRole("heading", { name: "Settings" });
    expect(cmdB()).toBe(true);
    expect(leaderB()).toBe(false);
    expect(screen.getByRole("status")).toHaveTextContent("⌘K B: not a command");
  });

  it("has back buttons to the inbox on settings and sessions when opened there", async () => {
    renderApp("/settings", { desktop: false });
    expect(await screen.findByRole("link", { name: "Back" })).toHaveAttribute("href", "/");
    cleanup();
    renderApp("/sessions", { desktop: false });
    expect(await screen.findByRole("link", { name: "Back" })).toHaveAttribute("href", "/");
  });

  it("goes back from Search to the inbox without growing the history", async () => {
    const router = renderApp("/", { desktop: false });
    const user = userEvent.setup();
    await user.click(await screen.findByRole("link", { name: "Search" }));
    expect(await screen.findByRole("heading", { name: "Sessions" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Back" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/"));
    expect(router.history.location.state.__TSR_index).toBe(0);
  });

  it("has the conversation's header: back, its title and the session menu, no tabs", async () => {
    renderApp("/agents/a1", { desktop: false });
    sendBaseline([alpha, beta]);
    const header = (await screen.findByRole("heading", { name: "Alpha work" })).closest("header");
    expect(within(header as HTMLElement).getByRole("link", { name: "Back" })).toHaveAttribute(
      "href",
      "/",
    );
    expect(screen.queryByRole("navigation", { name: "Conversation tabs" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Conversations" })).toBeNull();
    expect(screen.queryByTestId("status-bar")).toBeNull();
    const user = userEvent.setup();
    await user.click(within(header as HTMLElement).getByRole("button", { name: "Session menu" }));
    const sheet = await screen.findByRole("dialog", { name: "Alpha work" });
    for (const name of [
      "Review changes",
      "Session tree",
      "Fork",
      "Rename",
      "Compact",
      "Settings",
    ]) {
      expect(within(sheet).getByRole("button", { name })).toBeInTheDocument();
    }
    expect(within(sheet).getByTestId("connection")).toBeInTheDocument();
  });

  it("closes the session sheet on system back, staying on the conversation", async () => {
    const router = renderApp("/agents/a1", { desktop: false });
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Session details" }));
    expect(await screen.findByTestId("session-sheet")).toBeInTheDocument();
    expect(router.history.location.state.__TSR_index).toBe(1);
    act(() => router.history.back());
    await waitFor(() => expect(screen.queryByTestId("session-sheet")).toBeNull());
    expect(router.state.location.pathname).toBe("/agents/a1");
    expect(router.history.location.state.__TSR_index).toBe(0);
  });

  it("pops the sheet's history entry when it closes otherwise", async () => {
    const router = renderApp("/agents/a1", { desktop: false });
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Session menu" }));
    await screen.findByTestId("session-sheet");
    await user.keyboard("{Escape}");
    await waitFor(() => expect(router.history.location.state.__TSR_index).toBe(0));
    expect(router.state.location.pathname).toBe("/agents/a1");
  });
});
