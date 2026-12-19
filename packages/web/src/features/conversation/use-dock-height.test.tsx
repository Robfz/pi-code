import { render } from "@testing-library/react";
import { useRef, useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { useDockHeight } from "./use-dock-height";

let resize: () => void = () => {};

function Shell() {
  const [shell, setShell] = useState<HTMLDivElement | null>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const dock = useRef<HTMLDivElement>(null);
  useDockHeight(dock, shell, scroller);
  return (
    <div ref={setShell} data-testid="shell">
      <div ref={scroller} data-testid="scroller" />
      <div ref={dock} data-testid="dock" />
    </div>
  );
}

/** Gives `element` read-only layout metrics jsdom doesn't compute. */
function metrics(element: HTMLElement, values: Record<string, number>) {
  for (const [key, value] of Object.entries(values)) {
    Object.defineProperty(element, key, { configurable: true, get: () => value });
  }
}

afterEach(() => vi.unstubAllGlobals());

describe("useDockHeight", () => {
  function setup({ scrollTop }: { scrollTop: number }) {
    vi.stubGlobal(
      "ResizeObserver",
      class {
        constructor(callback: () => void) {
          resize = callback;
        }
        observe() {}
        disconnect() {}
      },
    );
    const view = render(<Shell />);
    const dock = view.getByTestId("dock");
    const scroller = view.getByTestId("scroller");
    metrics(scroller, { scrollHeight: 1000, clientHeight: 400 });
    scroller.scrollTop = scrollTop;
    return { ...view, dock, scroller, shell: view.getByTestId("shell") };
  }

  it("writes the dock's height to --dock-h as it changes", () => {
    const { dock, shell } = setup({ scrollTop: 0 });
    metrics(dock, { offsetHeight: 52 });
    resize();
    expect(shell.style.getPropertyValue("--dock-h")).toBe("52px");
    metrics(dock, { offsetHeight: 140 });
    resize();
    expect(shell.style.getPropertyValue("--dock-h")).toBe("140px");
  });

  it("keeps a transcript pinned to its bottom pinned as the dock grows", () => {
    const { dock, scroller, shell } = setup({ scrollTop: 600 });
    // The transcript's bottom padding follows --dock-h.
    Object.defineProperty(scroller, "scrollHeight", {
      configurable: true,
      get: () => 948 + (Number.parseFloat(shell.style.getPropertyValue("--dock-h")) || 52),
    });
    metrics(dock, { offsetHeight: 140 });
    resize();
    expect(scroller.scrollTop).toBe(1088);
  });

  it("leaves a transcript scrolled up where it is", () => {
    const { dock, scroller } = setup({ scrollTop: 200 });
    metrics(dock, { offsetHeight: 140 });
    resize();
    expect(scroller.scrollTop).toBe(200);
  });
});
