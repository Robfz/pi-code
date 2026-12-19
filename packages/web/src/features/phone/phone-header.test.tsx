import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { PhoneBackButton, useGoBack } from "./phone-header";

function Page() {
  const { goBack } = useGoBack({ to: "/" });
  return (
    <>
      <PhoneBackButton fallback={{ to: "/" }} />
      <button type="button" onClick={goBack}>
        Done
      </button>
    </>
  );
}

async function renderAt(entries: string[]) {
  const root = createRootRoute();
  const home = createRoute({ getParentRoute: () => root, path: "/", component: () => <p>home</p> });
  const page = createRoute({ getParentRoute: () => root, path: "/sessions", component: Page });
  const deep = createRoute({
    getParentRoute: () => root,
    path: "/settings",
    component: () => <PhoneBackButton fallback={{ to: "/" }} depth={2} />,
  });
  const router = createRouter({
    routeTree: root.addChildren([home, page, deep]),
    history: createMemoryHistory({ initialEntries: entries }),
  });
  await router.load();
  render(<RouterProvider router={router as never} />);
  return router;
}

describe("PhoneBackButton", () => {
  it("links to its fallback when the app opened on the page, in the page's entry", async () => {
    const router = await renderAt(["/sessions"]);
    const back = await screen.findByRole("link", { name: "Back" });
    expect(back).toHaveAttribute("href", "/");
    await userEvent.setup().click(back);
    await waitFor(() => expect(router.state.location.pathname).toBe("/"));
    // Pushed, the page would stay under the fallback, whose own back would return to it.
    expect(router.history.location.state.__TSR_index).toBe(0);
    expect(router.history.length).toBe(1);
  });

  it("goes back to the previous entry instead of pushing one", async () => {
    const router = await renderAt(["/"]);
    await act(() => router.navigate({ to: "/sessions" }));
    await userEvent.setup().click(await screen.findByRole("button", { name: "Back" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/"));
    expect(router.history.location.state.__TSR_index).toBe(0);
    expect(router.history.length).toBe(2);
  });

  it("goes back `depth` entries while that many lie below, else replaces with its fallback", async () => {
    const router = await renderAt(["/"]);
    await act(() => router.navigate({ to: "/sessions" }));
    await act(() => router.navigate({ to: "/settings" }));
    await userEvent.setup().click(await screen.findByRole("button", { name: "Back" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/"));
    expect(router.history.location.state.__TSR_index).toBe(0);

    // One entry below, fewer than two: the fallback, in this page's entry.
    await act(() => router.navigate({ to: "/settings" }));
    const back = await screen.findByRole("link", { name: "Back" });
    expect(back).toHaveAttribute("href", "/");
    await userEvent.setup().click(back);
    await waitFor(() => expect(router.state.location.pathname).toBe("/"));
    expect(router.history.location.state.__TSR_index).toBe(1);
  });
});

describe("useGoBack", () => {
  it("goes back to the previous entry", async () => {
    const router = await renderAt(["/"]);
    await act(() => router.navigate({ to: "/sessions" }));
    await userEvent.setup().click(await screen.findByRole("button", { name: "Done" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/"));
    expect(router.history.location.state.__TSR_index).toBe(0);
  });

  it("replaces the entry with its fallback when the app opened on the page", async () => {
    const router = await renderAt(["/sessions"]);
    await userEvent.setup().click(await screen.findByRole("button", { name: "Done" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/"));
    expect(router.history.length).toBe(1);
  });
});
