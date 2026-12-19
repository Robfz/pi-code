import { createContext, type RefObject, useContext, useEffect, useState } from "react";

/**
 * The scroller its descendants' `useNearViewport` observes against; without one, each element
 * looks for its nearest scrolling ancestor.
 */
export const ScrollRootContext = createContext<RefObject<Element | null> | null>(null);

/** The nearest ancestor that scrolls vertically; `null` (the viewport) without one. */
function scrollParent(element: Element): Element | null {
  for (let node = element.parentElement; node; node = node.parentElement) {
    if (/auto|scroll/.test(getComputedStyle(node).overflowY)) return node;
  }
  return null;
}

type Listener = (near: boolean) => void;

/** One observer per root, shared by the elements observed against it. */
const observers = new Map<
  Element | null,
  { observer: IntersectionObserver; listeners: Map<Element, Listener> }
>();

function observe(root: Element | null, element: Element, listener: Listener): () => void {
  let shared = observers.get(root);
  if (!shared) {
    const listeners = new Map<Element, Listener>();
    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) listeners.get(entry.target)?.(entry.isIntersecting);
      },
      { root, rootMargin: "100% 0px" },
    );
    shared = { observer, listeners };
    observers.set(root, shared);
  }
  const { observer, listeners } = shared;
  listeners.set(element, listener);
  observer.observe(element);
  return () => {
    listeners.delete(element);
    observer.unobserve(element);
    if (listeners.size > 0) return;
    observer.disconnect();
    observers.delete(root);
  };
}

/**
 * Whether `ref`'s element is within a screen of its scroller's view. Observed against the
 * scroller: a margin on the viewport doesn't reach past a scroller's clip. Always true without
 * `IntersectionObserver`.
 */
export function useNearViewport(ref: RefObject<Element | null>): boolean {
  const scrollRoot = useContext(ScrollRootContext);
  const [near, setNear] = useState(() => typeof IntersectionObserver === "undefined");
  useEffect(() => {
    const element = ref.current;
    if (typeof IntersectionObserver === "undefined" || !element) return;
    const root = scrollRoot ? scrollRoot.current : scrollParent(element);
    return observe(root, element, setNear);
  }, [ref, scrollRoot]);
  return near;
}
