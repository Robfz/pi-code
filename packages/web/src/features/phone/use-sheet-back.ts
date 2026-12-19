import { type ParsedLocation, type RouterHistory, useRouter } from "@tanstack/react-router";
import { useEffect, useRef } from "react";

/** A closed sheet's entry still on top of history, until its deferred `back()` runs. */
let orphan: ReturnType<typeof setTimeout> | undefined;
/** Markers stay in history state across reloads: this load's prefix keeps them from colliding. */
const LOAD = Math.random().toString(36).slice(2, 10);
let nextMarker = 0;
/** The history `guardSheetEntry` guards, and how to stop; set while it does. */
let guard: { history: RouterHistory; release(): void } | undefined;

/**
 * The router's scroll-restoration key (`getScrollRestorationKey`): its default, the entry's own
 * key, except that a sheet's entry shares its page's. With keys of their own, opening a sheet
 * would save the page's scroll offsets under the page's key and closing it would restore them,
 * scrolling a transcript that grew meanwhile back up and out of following its output.
 */
export function scrollRestorationKey(location: Pick<ParsedLocation, "href" | "state">) {
  return location.state.scrollKey ?? location.state.__TSR_key ?? location.href;
}

/**
 * While a sheet's entry is on top of history, a navigation pushing another entry takes that
 * entry's place instead, and one to the same page pops it: navigating from an open sheet, or
 * before a closed one's entry is popped (Fork, New conversation), leaves none of the sheet's
 * entries behind. A blocker makes every navigation wait a microtask, so it's installed only
 * until the top entry is no sheet's.
 */
function guardSheetEntry(history: RouterHistory) {
  if (guard?.history === history) return;
  guard?.release();
  const unblock = history.block({
    enableBeforeUnload: false,
    blockerFn: ({ currentLocation, nextLocation, action }) => {
      if (
        action !== "PUSH" ||
        currentLocation.state.sheet === undefined ||
        nextLocation.state.sheet !== undefined
      ) {
        return false;
      }
      // Queued, so the replacement lands after the history has handled the block, which rolls
      // its location back.
      queueMicrotask(() => {
        if (nextLocation.href === currentLocation.href) history.back();
        else history.replace(nextLocation.href, nextLocation.state);
      });
      return true;
    },
  });
  const release = () => {
    unblock();
    unsubscribe();
    guard = undefined;
  };
  const unsubscribe = history.subscribe(({ location }) => {
    if (location.state.sheet === undefined) release();
  });
  guard = { history, release };
}

/**
 * While `active`, the sheet owns a history entry, so system back (Android's gesture) closes it
 * (`onClose`) instead of leaving the page. Opening pushes the current location again, marked in
 * its state (`sheet`); closing any other way pops that entry a tick later, unless another sheet
 * opens meanwhile and takes the entry over (`replace`): going from one sheet to the next leaves
 * one entry. Navigating meanwhile replaces the entry (`guardSheetEntry`).
 */
export function useSheetBack(active: boolean, onClose: () => void): void {
  const router = useRouter();
  const close = useRef(onClose);
  useEffect(() => {
    close.current = onClose;
  });
  useEffect(() => {
    if (!active) return;
    const history = router.history;
    const marker = `sheet-${LOAD}-${++nextMarker}`;
    const { href, state } = history.location;
    const marked = { ...state, sheet: marker, scrollKey: scrollRestorationKey(history.location) };
    if (orphan !== undefined && state.sheet !== undefined) {
      clearTimeout(orphan);
      orphan = undefined;
      history.replace(href, marked);
    } else {
      history.push(href, marked);
    }
    guardSheetEntry(history);
    const unsubscribe = history.subscribe(({ location }) => {
      if (location.state.sheet !== marker) close.current();
    });
    return () => {
      unsubscribe();
      if (history.location.state.sheet !== marker) return;
      const timer = setTimeout(() => {
        if (orphan === timer) orphan = undefined;
        if (history.location.state.sheet === marker) history.back();
      }, 0);
      orphan = timer;
    };
  }, [active, router]);
}
