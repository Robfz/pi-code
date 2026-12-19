import type { AgentInfo } from "@pi-code/protocol";
import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { makeAgent } from "@/test/fixtures";
import { hydratedStore, renderWithStore, stubFetch } from "@/test/render";
import { SidebarStrip } from "./sidebar-strip";

/** Live agents, newest first in the Active order (each started a minute before the previous). */
function agents(count: number, patch: (index: number) => Partial<AgentInfo> = () => ({})) {
  return Array.from({ length: count }, (_, index) =>
    makeAgent({
      id: `a${index + 1}`,
      cwd: `/home/me/p${index + 1}`,
      sessionName: `Task ${index + 1}`,
      startedAt: new Date(Date.UTC(2026, 0, 1, 12, 59 - index)).toISOString(),
      ...patch(index),
    }),
  );
}

async function renderStrip(list: AgentInfo[], path = "/") {
  stubFetch((call) =>
    call.url === "/api/projects"
      ? [200, { projects: [] }]
      : call.url === "/api/fs/dirs"
        ? [200, { dirs: [] }]
        : undefined,
  );
  const result = await renderWithStore(
    <SidebarStrip toggle={<button type="button">Toggle sidebar</button>} />,
    hydratedStore(),
  );
  act(() =>
    result.registry.live.setState({
      loaded: true,
      connection: "live",
      agents: Object.fromEntries(list.map((agent) => [agent.id, agent])),
    }),
  );
  await result.router.navigate({ to: path });
  return result;
}

const strip = () => screen.getByRole("navigation", { name: "Active conversations" });
const entries = () => within(strip()).getAllByRole("link");

afterEach(() => vi.unstubAllGlobals());

describe("SidebarStrip", () => {
  it("numbers the Active list by ⌘K slot, named with title, folder and status", async () => {
    await renderStrip(agents(3));
    expect(entries().map((entry) => entry.textContent)).toEqual(["1", "2", "3"]);
    expect(entries().map((entry) => entry.getAttribute("aria-label"))).toEqual([
      "1 Task 1 (p1), Idle",
      "2 Task 2 (p2), Idle",
      "3 Task 3 (p3), Idle",
    ]);
    expect(entries()[1]).toHaveAttribute("href", "/agents/a2");
    expect(strip().previousElementSibling).toHaveTextContent("Toggle sidebar");
  });

  it("tints each number by status; Working puts it in the spinner", async () => {
    const statuses: Partial<AgentInfo>[] = [
      { attention: "input" },
      { attention: "failed" },
      { attention: "finished" },
      {},
      { isStreaming: true },
    ];
    await renderStrip(agents(5, (index) => statuses[index] ?? {}));
    const tint = (index: number) => entries()[index]?.querySelector("span");
    expect(tint(0)).toHaveClass("text-status-input-text");
    expect(tint(1)).toHaveClass("text-status-error-text");
    expect(tint(2)).toHaveClass("text-status-done-text");
    expect(tint(3)).toHaveClass("text-status-idle");
    const working = entries()[4] as HTMLElement;
    expect(working).toHaveTextContent("5");
    expect(working.querySelector("svg.animate-spin")).not.toBeNull();
    expect(working.querySelector("span")).toHaveClass("text-muted-foreground");
    expect(working).toHaveAccessibleName("5 Task 5 (p5), Working");
  });

  it("shows entries past nine as their status mark, without a number", async () => {
    await renderStrip(agents(11, (index) => (index === 10 ? { attention: "input" } : {})));
    expect(entries()).toHaveLength(11);
    expect(entries()[8]).toHaveTextContent("9");
    for (const entry of entries().slice(9)) expect(entry).toHaveTextContent("");
    expect(within(entries()[9] as HTMLElement).getByRole("img", { name: "Idle" })).toBeVisible();
    expect(
      within(entries()[10] as HTMLElement).getByRole("img", { name: "Needs input" }),
    ).toBeVisible();
    expect(entries()[10]).toHaveAccessibleName("11 Task 11 (p11), Needs input");
  });

  it("marks the route's agent's entry current", async () => {
    await renderStrip(agents(2), "/agents/a2");
    expect(entries()[1]).toHaveAttribute("aria-current", "page");
    expect(entries()[1]).toHaveClass("bg-sidebar-accent");
    expect(entries()[0]).not.toHaveAttribute("aria-current");
  });

  it("ends with the connection dot, Open folder and Settings", async () => {
    await renderStrip([]);
    expect(within(strip()).queryAllByRole("link")).toEqual([]);
    const connection = screen.getByTestId("connection");
    expect(connection).toHaveAttribute("data-state", "live");
    expect(connection).toHaveAttribute("title", "Live");
    expect(within(connection).getByText("Live")).toHaveClass("sr-only");
    expect(screen.getByRole("link", { name: "Settings" })).toHaveAttribute("href", "/settings");
    await userEvent.setup().click(screen.getByRole("button", { name: "Open folder" }));
    const picker = await screen.findByTestId("project-picker");
    expect(within(picker).getByRole("heading", { name: "Open folder" })).toBeInTheDocument();
  });
});
