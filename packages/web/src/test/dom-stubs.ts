/** jsdom stand-ins for viewport and layout APIs. */

import { vi } from "vitest";

/** Make `matchMedia(query)` report `matches` (e.g. a desktop-width screen). */
export function stubMatchMedia(matches: (query: string) => boolean): void {
  vi.stubGlobal("matchMedia", (query: string) => ({
    matches: matches(query),
    media: query,
    onchange: null,
    addListener: () => {},
    removeListener: () => {},
    addEventListener: () => {},
    removeEventListener: () => {},
    dispatchEvent: () => false,
  }));
}
