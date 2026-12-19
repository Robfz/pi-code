import {
  type AgentInfo,
  initialLiveState,
  type RepoLayout,
  type StreamedSession,
} from "@pi-code/protocol";
import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { makeAgent } from "@/test/fixtures";
import { type FetchCall, hydratedStore, renderWithStore, stubFetch } from "@/test/render";
import { useSessionMenuItems } from "./session-menu-items";

/** The hook's items as plain buttons, Stop run last. */
function Probe() {
  const { items, stop } = useSessionMenuItems();
  return (
    <ul>
      {[...items, ...(stop ? [stop] : [])].map((item) => (
        <li key={item.id}>
          <button type="button" disabled={item.disabled} onClick={item.run}>
            {item.label}
          </button>
        </li>
      ))}
    </ul>
  );
}

const CWD = "/home/me/alpha";

async function renderItems({
  agent = makeAgent({ id: "a1", cwd: CWD }),
  sessions = [],
  running = false,
  handler,
}: {
  agent?: AgentInfo;
  sessions?: StreamedSession[];
  running?: boolean;
  handler?: (call: FetchCall) => Promise<[number, unknown] | undefined> | undefined;
} = {}) {
  const { calls } = stubFetch(handler);
  const live = initialLiveState();
  const store = hydratedStore({
    agent,
    ...(running && { live: { ...live, run: { ...live.run, active: true, startedAt: 0 } } }),
  });
  const result = await renderWithStore(<Probe />, store);
  act(() =>
    result.registry.live.setState({ loaded: true, agents: { [agent.id]: agent }, sessions }),
  );
  await result.router.navigate({ to: "/agents/$agentId", params: { agentId: agent.id } });
  return { ...result, calls, user: userEvent.setup() };
}

const button = (name: string) => screen.getByRole("button", { name });
/** A promise that never settles: the request stays pending. */
const never = () => new Promise<never>(() => {});

afterEach(() => vi.unstubAllGlobals());

describe("useSessionMenuItems", () => {
  it("leaves every action on for a ready agent in a folder on disk", async () => {
    await renderItems();
    for (const name of ["Fork", "Rename", "Compact", "New conversation in this folder"]) {
      expect(button(name)).toBeEnabled();
    }
  });

  it("turns Fork, Rename and Compact off until pi is ready", async () => {
    await renderItems({ agent: makeAgent({ id: "a1", cwd: CWD, status: "starting" }) });
    for (const name of ["Fork", "Rename", "Compact"]) expect(button(name)).toBeDisabled();
    expect(button("Review changes")).toBeEnabled();
    expect(button("Delete conversation")).toBeEnabled();
  });

  it("turns New conversation off in a repo's container folder", async () => {
    const repo = "/home/me/pi-code";
    const layout: RepoLayout = {
      repo,
      role: "container",
      main: `${repo}/main`,
      worktrees: repo,
    };
    await renderItems({ agent: makeAgent({ id: "a1", cwd: repo, layout }) });
    expect(button("New conversation in this folder")).toBeDisabled();
  });

  it("turns New conversation off in a missing folder", async () => {
    await renderItems({
      agent: makeAgent({ id: "a1", cwd: CWD, sessionFile: "/s/a1.jsonl" }),
      sessions: [
        {
          id: "s1",
          file: "/s/a1.jsonl",
          cwd: CWD,
          missing: true,
          createdAt: "2026-01-01T00:00:00.000Z",
        },
      ],
    });
    expect(button("New conversation in this folder")).toBeDisabled();
  });

  it("turns New conversation off while one starts", async () => {
    const { user, calls } = await renderItems({
      handler: (call) =>
        call.url === "/api/agents" && call.method === "POST" ? never() : undefined,
    });
    await user.click(button("New conversation in this folder"));
    await waitFor(() => expect(button("New conversation in this folder")).toBeDisabled());
    expect(calls.filter((c) => c.url === "/api/agents").map((c) => c.body)).toEqual([{ cwd: CWD }]);
  });

  it("offers Stop run only while running, off while the stop runs", async () => {
    const { user, calls } = await renderItems({
      running: true,
      handler: (call) => (call.url === "/api/agents/a1/rpc" ? never() : undefined),
    });
    expect(button("Stop run")).toBeEnabled();
    await user.click(button("Stop run"));
    await waitFor(() => expect(button("Stop run")).toBeDisabled());
    expect(calls.filter((c) => c.url === "/api/agents/a1/rpc").map((c) => c.body)).toEqual([
      { type: "abort" },
    ]);
  });

  it("has no Stop run while idle", async () => {
    await renderItems();
    expect(screen.queryByRole("button", { name: "Stop run" })).toBeNull();
  });
});
