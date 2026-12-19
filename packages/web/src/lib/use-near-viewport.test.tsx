import { act, render } from "@testing-library/react";
import { type ReactNode, useRef } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ScrollRootContext, useNearViewport } from "./use-near-viewport";

interface StubObserver {
  callback: IntersectionObserverCallback;
  options?: IntersectionObserverInit;
  targets: Set<Element>;
  disconnected: boolean;
}

let observers: StubObserver[] = [];

beforeEach(() => {
  observers = [];
  vi.stubGlobal(
    "IntersectionObserver",
    class {
      stub: StubObserver;
      constructor(callback: IntersectionObserverCallback, options?: IntersectionObserverInit) {
        this.stub = { callback, options, targets: new Set(), disconnected: false };
        observers.push(this.stub);
      }
      observe(target: Element) {
        this.stub.targets.add(target);
      }
      unobserve(target: Element) {
        this.stub.targets.delete(target);
      }
      disconnect() {
        this.stub.disconnected = true;
      }
    },
  );
});
afterEach(() => vi.unstubAllGlobals());

function Probe({ id }: { id: string }) {
  const ref = useRef<HTMLDivElement>(null);
  const near = useNearViewport(ref);
  return (
    <div ref={ref} data-testid={id} data-near={near}>
      {id}
    </div>
  );
}

function fire(observer: StubObserver, target: Element, isIntersecting: boolean) {
  act(() =>
    observer.callback(
      [{ target, isIntersecting } as IntersectionObserverEntry],
      {} as IntersectionObserver,
    ),
  );
}

describe("useNearViewport", () => {
  it("observes against the nearest scrolling ancestor, a screen beyond its view", () => {
    const { getByTestId } = render(
      <div data-testid="scroller" style={{ overflowY: "auto" }}>
        <div>
          <Probe id="a" />
        </div>
      </div>,
    );
    expect(observers).toHaveLength(1);
    expect(observers[0]?.options).toEqual({
      root: getByTestId("scroller"),
      rootMargin: "100% 0px",
    });
  });

  it("observes against the scroll root from context", () => {
    function Screen({ children }: { children: ReactNode }) {
      const scrollRef = useRef<HTMLDivElement>(null);
      return (
        <div ref={scrollRef} data-testid="scroller">
          <ScrollRootContext.Provider value={scrollRef}>{children}</ScrollRootContext.Provider>
        </div>
      );
    }
    const { getByTestId } = render(
      <Screen>
        <Probe id="a" />
      </Screen>,
    );
    expect(observers[0]?.options?.root).toBe(getByTestId("scroller"));
  });

  it("shares one observer per root, and follows the element in and out of range", () => {
    const { getByTestId, unmount } = render(
      <div style={{ overflowY: "auto" }}>
        <Probe id="a" />
        <Probe id="b" />
      </div>,
    );
    expect(observers).toHaveLength(1);
    const [observer] = observers as [StubObserver];
    const a = getByTestId("a");
    const b = getByTestId("b");
    expect([...observer.targets]).toEqual([a, b]);
    expect(a).toHaveAttribute("data-near", "false");

    fire(observer, a, true);
    expect(a).toHaveAttribute("data-near", "true");
    expect(b).toHaveAttribute("data-near", "false");
    fire(observer, a, false);
    expect(a).toHaveAttribute("data-near", "false");

    unmount();
    expect(observer.targets.size).toBe(0);
    expect(observer.disconnected).toBe(true);
  });
});
