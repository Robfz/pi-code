import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
  useNavigate,
} from "@tanstack/react-router";
import { act, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { scrollRestorationKey, useSheetBack } from "./use-sheet-back";

let setSheet: (sheet: string | null) => void = () => {};
const closed = vi.fn();

/** Two sheets, at most one open (`setSheet`), each registered with `useSheetBack`. */
function Sheet({ name, open, onClose }: { name: string; open: boolean; onClose(): void }) {
  useSheetBack(open, onClose);
  return open ? <p>{name} open</p> : null;
}

function Page() {
  const [sheet, set] = useState<string | null>(null);
  const navigate = useNavigate();
  setSheet = set;
  const close = (name: string) => () => {
    closed(name);
    set(null);
  };
  return (
    <>
      <Sheet name="menu" open={sheet === "menu"} onClose={close("menu")} />
      <Sheet name="rename" open={sheet === "rename"} onClose={close("rename")} />
      <button
        type="button"
        onClick={() => {
          set(null);
          void navigate({ to: "/settings", replace: true });
        }}
      >
        Leave
      </button>
      <button type="button" onClick={() => void navigate({ to: "/settings" })}>
        Settings
      </button>
      <button type="button" onClick={() => void navigate({ to: "/" })}>
        Here
      </button>
    </>
  );
}

async function renderPage() {
  const root = createRootRoute({ component: Outlet });
  const page = createRoute({ getParentRoute: () => root, path: "/", component: Page });
  const other = createRoute({
    getParentRoute: () => root,
    path: "/settings",
    component: () => <p>settings</p>,
  });
  const router = createRouter({
    routeTree: root.addChildren([page, other]),
    history: createMemoryHistory({ initialEntries: ["/"] }),
  });
  await router.load();
  render(<RouterProvider router={router as never} />);
  await screen.findByRole("button", { name: "Leave" });
  return router;
}

const index = (router: Awaited<ReturnType<typeof renderPage>>) =>
  router.history.location.state.__TSR_index;

beforeEach(() => vi.useFakeTimers({ shouldAdvanceTime: true }));
afterEach(() => {
  vi.useRealTimers();
  closed.mockReset();
});

describe("useSheetBack", () => {
  it("pushes the page again while a sheet is open; system back closes the sheet", async () => {
    const router = await renderPage();
    act(() => setSheet("menu"));
    expect(index(router)).toBe(1);
    expect(router.history.location.pathname).toBe("/");
    expect(router.history.location.state.sheet).toMatch(/^sheet-/);

    act(() => router.history.back());
    expect(closed).toHaveBeenCalledWith("menu");
    expect(screen.queryByText("menu open")).toBeNull();
    act(() => vi.runAllTimers());
    expect(index(router)).toBe(0);
    expect(router.history.location.pathname).toBe("/");
  });

  it("pops its entry a tick after closing some other way", async () => {
    const router = await renderPage();
    act(() => setSheet("menu"));
    act(() => setSheet(null));
    expect(index(router)).toBe(1);
    act(() => vi.runAllTimers());
    expect(index(router)).toBe(0);
    expect(closed).not.toHaveBeenCalled();
  });

  it("hands its entry to the next sheet, so going from sheet to sheet leaves one entry", async () => {
    const router = await renderPage();
    act(() => setSheet("menu"));
    act(() => setSheet("rename"));
    act(() => vi.runAllTimers());
    expect(screen.getByText("rename open")).toBeInTheDocument();
    expect(index(router)).toBe(1);

    act(() => router.history.back());
    expect(closed).toHaveBeenCalledWith("rename");
    expect(index(router)).toBe(0);
  });

  it("leaves the history alone when the sheet's entry was replaced by a navigation", async () => {
    const router = await renderPage();
    act(() => setSheet("menu"));
    await act(async () => screen.getByRole("button", { name: "Leave" }).click());
    act(() => vi.runAllTimers());
    expect(router.history.location.pathname).toBe("/settings");
    expect(index(router)).toBe(1);
  });

  it("lets a page pushed from an open sheet take the sheet's entry", async () => {
    const router = await renderPage();
    act(() => setSheet("menu"));
    await act(async () => screen.getByRole("button", { name: "Settings" }).click());
    await vi.waitFor(() => expect(router.history.location.pathname).toBe("/settings"));
    expect(closed).toHaveBeenCalledWith("menu");
    expect(index(router)).toBe(1);
    act(() => router.history.back());
    expect(router.history.location.pathname).toBe("/");
    expect(router.history.location.state.sheet).toBeUndefined();
  });

  it("pops the sheet's entry for a navigation to the same page", async () => {
    const router = await renderPage();
    act(() => setSheet("menu"));
    await act(async () => screen.getByRole("button", { name: "Here" }).click());
    await vi.waitFor(() => expect(index(router)).toBe(0));
    expect(closed).toHaveBeenCalledWith("menu");
    expect(router.history.location.state.sheet).toBeUndefined();
  });

  it("lets a page pushed before a closed sheet's entry is popped take that entry", async () => {
    const router = await renderPage();
    act(() => setSheet("menu"));
    act(() => setSheet(null));
    await act(async () => screen.getByRole("button", { name: "Settings" }).click());
    act(() => vi.runAllTimers());
    await vi.waitFor(() => expect(router.history.location.pathname).toBe("/settings"));
    expect(index(router)).toBe(1);
  });

  it("closes on back to an entry a sheet marked before a reload", async () => {
    const router = await renderPage();
    act(() => setSheet("menu"));
    const count = Number(router.history.location.state.sheet?.split("-").at(-1));
    act(() => setSheet(null));
    act(() => vi.runAllTimers());
    // What a reload leaves: an entry marked by the previous load's sheet with the count the
    // next sheet gets.
    const stale = `sheet-${count + 1}`;
    act(() => router.history.replace("/", { sheet: stale }));
    act(() => setSheet("menu"));
    expect(router.history.location.state.sheet).not.toBe(stale);
    act(() => router.history.back());
    expect(closed).toHaveBeenCalledWith("menu");
  });

  it("gives a sheet's entry its page's scroll-restoration key", async () => {
    const router = await renderPage();
    const page = scrollRestorationKey(router.history.location);
    act(() => setSheet("menu"));
    expect(scrollRestorationKey(router.history.location)).toBe(page);
    act(() => setSheet("rename"));
    expect(scrollRestorationKey(router.history.location)).toBe(page);
  });
});
