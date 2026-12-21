/**
 * The desktop shell's widths (`docs/design/05-desktop.md`, "Layout"): the sidebar docked at
 * `SIDEBAR_WIDTH` or collapsed to its `STRIP_WIDTH` strip, then the main panel and, while open,
 * the review pane, both inset `PANEL_GAP` from the window's edges and from each other. Beside the
 * open pane the main panel keeps the half it gets with the sidebar docked, whatever the sidebar's
 * state, and the pane takes the rest, so collapsing the sidebar widens only the pane. The shell
 * hands them to CSS (`shellStyle`).
 */

import type { CSSProperties } from "react";

export const SIDEBAR_WIDTH = 280;
export const STRIP_WIDTH = 52;
export const PANEL_GAP = 8;

/**
 * The shell's CSS variables beside a `side` px sidebar: `--side-width`, `--panel-gap` (the
 * panels' inset from the window and each other) and `--pane-width`: the room right of the sidebar
 * less the gaps, minus the main panel's half of that room beside the docked sidebar.
 */
export function shellStyle(side: number): CSSProperties {
  const gaps = 2 * PANEL_GAP;
  return {
    "--side-width": `${side}px`,
    "--panel-gap": `${PANEL_GAP}px`,
    "--pane-width": `calc(100vw - ${side + gaps}px - (100vw - ${SIDEBAR_WIDTH + gaps}px) / 2)`,
  } as CSSProperties;
}
