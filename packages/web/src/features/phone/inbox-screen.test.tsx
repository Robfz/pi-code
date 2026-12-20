import type { RepoLayout, SessionSummary } from "@pi-code/protocol";
import { QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
} from "@tanstack/react-router";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { DeleteConversationProvider } from "@/features/sessions/delete-conversation";
import { WorktreeActionsProvider } from "@/features/worktrees/worktree-actions";
import { createQueryClient } from "@/lib/query-client";
import { LiveRegistryProvider } from "@/store/context";
import { type LiveOverview, LiveRegistry } from "@/store/live-registry";
import { makeAgent } from "@/test/fixtures";
import { stubFetch } from "@/test/render";
import { InboxScreen } from "./inbox-screen";

const ago = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString();

function session(patch: Partial<SessionSummary> & { file: string }): SessionSummary {
  return {
    id: patch.file,
    cwd: "/home/me/alpha",
    createdAt: ago(600),
    updatedAt: ago(5),
    ...patch,
  };
}

const R = "/home/me/pi-code";
const layout = (role: RepoLayout["role"], missing = false): RepoLayout => ({
  repo: R,
  role,
  main: `${R}/main`,
  worktrees: R,
  ...(missing ? { missing: true as const } : {}),
});

const ask = makeAgent({
  id: "ask",
  cwd: "/home/me/alpha",
  sessionName: "Asks",
  attention: "input",
});
const run = makeAgent({
  id: "run",
  cwd: `${R}/main`,
  layout: layout("main"),
  sessionName: "Runs",
  isStreaming: true,
  startedAt: ago(2),
});

const overview: Partial<LiveOverview> = {
  loaded: true,
  connection: "live",
  agents: {
    ask,
    run,
    done: makeAgent({
      id: "done",
      cwd: `${R}/wt`,
      layout: layout("worktree"),
      sessionName: "Done",
      attention: "finished",
      startedAt: ago(3),
    }),
  },
  sessions: [
    session({ file: "/s/old.jsonl", firstMessage: "Older talk", lastPromptAt: ago(60) }),
    session({
      file: "/s/gone.jsonl",
      cwd: `${R}/gone`,
      firstMessage: "In a gone worktree",
      layout: layout("worktree", true),
      lastPromptAt: ago(90),
    }),
  ],
  branches: { [`${R}/main`]: "main", [`${R}/wt`]: "feature/wt" },
  sidebar: { pinned: [R], collapsed: [], mains: {} },
};

async function renderInbox(live: Partial<LiveOverview> = overview) {
  const queryClient = createQueryClient();
  queryClient.setDefaultOptions({ queries: { retry: false } });
  const registry = new LiveRegistry(queryClient);
  registry.live.setState(live);
  const root = createRootRoute({
    component: () => (
      <QueryClientProvider client={queryClient}>
        <LiveRegistryProvider registry={registry}>
          <WorktreeActionsProvider>
            <DeleteConversationProvider>
              <Outlet />
            </DeleteConversationProvider>
          </WorktreeActionsProvider>
        </LiveRegistryProvider>
      </QueryClientProvider>
    ),
  });
  const index = createRoute({
    getParentRoute: () => root,
    path: "/",
    validateSearch: (search: Record<string, unknown>): { new?: true } =>
      search.new === undefined ? {} : { new: true },
    component: InboxScreen,
  });
  const elsewhere = createRoute({ getParentRoute: () => root, path: "$", component: () => null });
  const router = createRouter({
    routeTree: root.addChildren([index, elsewhere]),
    history: createMemoryHistory({ initialEntries: ["/"] }),
  });
  await router.load();
  render(<RouterProvider router={router as never} />);
  await screen.findByRole("heading", { name: "Inbox", level: 1 });
  return router;
}

const tile = (name: string) => screen.getByRole("button", { name: new RegExp(`^${name}, `) });
const sections = () =>
  screen.queryAllByRole("region").map((region) => region.getAttribute("aria-label"));
const titles = (region: HTMLElement) =>
  within(region)
    .getAllByTestId("conversation-row-title")
    .map((title) => title.textContent);

afterEach(() => vi.unstubAllGlobals());

describe("InboxScreen", () => {
  it("sums up what's working and what needs the user under the title", async () => {
    stubFetch();
    await renderInbox();
    expect(screen.getByText("1 working")).toBeInTheDocument();
    expect(screen.getByText("1 needs you")).toHaveClass("text-status-input-text");
  });

  it("leaves the zero part and the separator out of the summary", async () => {
    stubFetch();
    await renderInbox({ ...overview, agents: { run } });
    const summary = screen.getByText("1 working").parentElement as HTMLElement;
    expect(summary).toHaveTextContent(/^1 working$/);
    expect(summary.querySelector("[data-slot=working-dots]")).not.toBeNull();
  });

  it("says how many need the user, without the working part when none works", async () => {
    stubFetch();
    await renderInbox({
      ...overview,
      agents: { ask, ask2: { ...ask, id: "ask2", sessionName: "Asks too" } },
    });
    const summary = screen.getByText("2 need you").parentElement as HTMLElement;
    expect(summary).toHaveTextContent(/^2 need you$/);
    expect(summary.querySelector("[data-slot=working-dots]")).toBeNull();
  });

  it("has no summary when nothing works or waits", async () => {
    stubFetch();
    await renderInbox({ ...overview, agents: {} });
    expect(screen.queryByText(/working|need/)).toBeNull();
  });

  it("counts the tiles and lists Needs you, then Active, then the groups, pinned first", async () => {
    stubFetch();
    await renderInbox();
    expect(tile("All")).toHaveAttribute("aria-label", "All, 5");
    expect(tile("Working")).toHaveAttribute("aria-label", "Working, 1");
    expect(tile("Needs you")).toHaveAttribute("aria-label", "Needs you, 1");
    expect(tile("Done")).toHaveAttribute("aria-label", "Done, 1");
    expect(tile("All")).toHaveAttribute("aria-pressed", "true");
    expect(sections()).toEqual(["Needs you", "Active", "pi-code", "alpha"]);
    const needs = screen.getByRole("region", { name: "Needs you" });
    expect(titles(needs)).toEqual(["Asks"]);
    expect(needs).toHaveTextContent("Waiting for you · alpha");
    // The live agents, each with its branch and group, without the repo's actions.
    const active = screen.getByRole("region", { name: "Active" });
    expect(titles(active)).toEqual(["Runs", "Done"]);
    expect(within(active).getByRole("link", { name: /Runs/ })).toHaveTextContent("main · pi-code");
    expect(within(active).getByRole("link", { name: /Done/ })).toHaveTextContent(
      "feature/wt · pi-code",
    );
    expect(within(active).getByRole("img", { name: "Working" })).toBeInTheDocument();
    expect(within(active).getByRole("img", { name: "Finished" })).toBeInTheDocument();
    expect(within(active).queryByRole("button", { name: /^Worktree actions/ })).toBeNull();
    expect(active.querySelector("h2 svg.lucide-zap")).not.toBeNull();
    const repo = screen.getByRole("region", { name: "pi-code" });
    expect(titles(repo)).toEqual(["In a gone worktree"]);
  });

  it("filters by a tile and returns to All when it's tapped again", async () => {
    stubFetch();
    await renderInbox();
    const user = userEvent.setup();
    await user.click(tile("Working"));
    expect(tile("Working")).toHaveAttribute("aria-pressed", "true");
    expect(sections()).toEqual(["Active"]);
    expect(titles(screen.getByRole("region", { name: "Active" }))).toEqual(["Runs"]);
    await user.click(tile("Done"));
    expect(sections()).toEqual(["Active"]);
    expect(titles(screen.getByRole("region", { name: "Active" }))).toEqual(["Done"]);
    await user.click(tile("Done"));
    expect(tile("All")).toHaveAttribute("aria-pressed", "true");
    expect(sections()).toEqual(["Needs you", "Active", "pi-code", "alpha"]);
  });

  it("says so when a filter leaves nothing", async () => {
    stubFetch();
    const { done: _, ...agents } = overview.agents ?? {};
    await renderInbox({ ...overview, agents });
    await userEvent.setup().click(tile("Done"));
    expect(tile("Done")).toHaveAttribute("aria-label", "Done, 0");
    expect(sections()).toEqual([]);
    expect(screen.getByText("Nothing under Done.")).toBeInTheDocument();
  });

  it("links live agents and resumes sessions; a missing worktree's session doesn't open", async () => {
    const { calls } = stubFetch((call) =>
      call.method === "POST" ? [201, { agent: makeAgent({ id: "resumed" }) }] : undefined,
    );
    const router = await renderInbox();
    expect(screen.getByRole("link", { name: /Asks/ })).toHaveAttribute("href", "/agents/ask");
    expect(screen.getByRole("button", { name: /In a gone worktree/ })).toBeDisabled();
    await userEvent.setup().click(screen.getByRole("button", { name: /Older talk/ }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/agents/resumed"));
    expect(calls.find((call) => call.method === "POST")?.body).toEqual({
      sessionFile: "/s/old.jsonl",
    });
  });

  it("offers a repo's worktree actions from its section header", async () => {
    stubFetch();
    await renderInbox();
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "Worktree actions for pi-code" }));
    expect(await screen.findByRole("menuitem", { name: "New worktree" })).toBeInTheDocument();
    expect(
      screen.getByRole("menuitem", { name: "Remove worktree pi-code/wt" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("menuitem", { name: "Remove worktree pi-code/gone" }),
    ).toBeInTheDocument();
    expect(screen.queryByRole("menuitem", { name: /pi-code\/main/ })).toBeNull();
    await user.click(screen.getByRole("menuitem", { name: "Remove worktree pi-code/wt" }));
    expect(await screen.findByRole("dialog", { name: "Remove wt?" })).toBeInTheDocument();
  });

  it("has Search and New conversation on the header's left, Settings on its right", async () => {
    stubFetch();
    await renderInbox();
    const header = screen.getByTestId("phone-header");
    const controls = [...header.querySelectorAll("a, button, [data-testid=compact-title]")];
    expect(controls.map((c) => c.getAttribute("aria-label") ?? c.textContent)).toEqual([
      "Search",
      "New conversation",
      "Inbox",
      "Settings",
    ]);
  });

  it("opens the new-conversation picker from the header and from the composer pill", async () => {
    stubFetch();
    await renderInbox();
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "Ask pi to build…" }));
    expect(await screen.findByTestId("project-picker")).toBeInTheDocument();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByTestId("project-picker")).toBeNull());
    await user.click(screen.getByRole("button", { name: "New conversation" }));
    expect(await screen.findByTestId("project-picker")).toBeInTheDocument();
  });

  it("shows the compact title once the large one has scrolled away", async () => {
    stubFetch();
    await renderInbox();
    const scroller = screen.getByTestId("inbox-scroll");
    const compact = screen.getByTestId("compact-title");
    expect(compact).toHaveTextContent("Inbox");
    expect(compact).toHaveClass("opacity-0");
    scroller.scrollTop = 100;
    fireEvent.scroll(scroller);
    expect(compact).toHaveClass("opacity-100");
  });
});
