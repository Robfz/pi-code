import { type RefObject, useEffect } from "react";

/** Within this of its end, a scroller counts as pinned to the bottom. */
const PINNED_PX = 4;

/**
 * Writes the dock's height to `--dock-h` on `shell` whenever it changes (a ResizeObserver: the
 * pill, the card, the queued chip, widgets), so the transcript's bottom padding and the fade
 * above the dock follow it. A scroller (`scrollRef`) at its bottom stays there as the dock grows.
 */
export function useDockHeight(
  dockRef: RefObject<HTMLElement | null>,
  shell: HTMLElement | null,
  scrollRef: RefObject<HTMLElement | null>,
): void {
  useEffect(() => {
    const dock = dockRef.current;
    if (!dock || !shell || typeof ResizeObserver === "undefined") return;
    const update = () => {
      const scroller = scrollRef.current;
      const pinned =
        scroller !== null &&
        scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < PINNED_PX;
      shell.style.setProperty("--dock-h", `${dock.offsetHeight}px`);
      if (scroller && pinned) scroller.scrollTop = scroller.scrollHeight;
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(dock);
    return () => observer.disconnect();
  }, [dockRef, shell, scrollRef]);
}
