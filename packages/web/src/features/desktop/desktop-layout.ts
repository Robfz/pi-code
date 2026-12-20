/**
 * The desktop shell's widths (`docs/design/05-desktop.md`, "Layout"): the sidebar docked at
 * `SIDEBAR_WIDTH` or collapsed to its `STRIP_WIDTH` strip, then the main panel and, while open,
 * the review pane, both inset `PANEL_GAP` from the window's edges and from each other. The pane
 * takes half of the room right of the sidebar, at most `PANE_MAX`; while that would leave the
 * main panel under `MAIN_MIN`, the sidebar collapses to the strip (`sidebarReducer`). The shell
 * hands them to CSS (`shellStyle`).
 */

import type { CSSProperties } from "react";

export const SIDEBAR_WIDTH = 280;
export const STRIP_WIDTH = 52;
export const PANEL_GAP = 8;
export const PANE_MAX = 640;
export const MAIN_MIN = 560;

/** The room for the main panel and the pane beside a `side` px sidebar in a `viewport` px window. */
function room(viewport: number, side: number): number {
  return viewport - side - 2 * PANEL_GAP;
}

/** The review pane's width: half of the room, at most `PANE_MAX` (`--pane-width` in CSS). */
export function paneWidth(viewport: number, side: number): number {
  return Math.min(PANE_MAX, room(viewport, side) / 2);
}

/**
 * The shell's CSS variables beside a `side` px sidebar: `--side-width`, `--panel-gap` (the
 * panels' inset from the window and each other) and `--pane-width` (`paneWidth` on the window's
 * width).
 */
export function shellStyle(side: number): CSSProperties {
  return {
    "--side-width": `${side}px`,
    "--panel-gap": `${PANEL_GAP}px`,
    "--pane-width": `min(${PANE_MAX}px, (100vw - ${side + 2 * PANEL_GAP}px) / 2)`,
  } as CSSProperties;
}

/** The main panel's width beside the open review pane. */
export function mainWidth(viewport: number, side: number): number {
  return room(viewport, side) - paneWidth(viewport, side);
}

/**
 * From this width the main panel keeps `MAIN_MIN` beside the open sidebar and the open pane:
 * below `2 × PANE_MAX` of room the pane takes half, so the room must be `2 × MAIN_MIN`.
 */
export const ROOMY_QUERY = `(min-width: ${SIDEBAR_WIDTH + 2 * PANEL_GAP + 2 * MAIN_MIN}px)`;

export interface SidebarState {
  open: boolean;
  /** Collapsed for the review pane, to reopen once the pane no longer crowds the main panel. */
  autoCollapsed: boolean;
}

export type SidebarEvent =
  /** The user's toggle (button, ⌘B): it settles the state, ending any automatic collapse. */
  | { type: "toggle" }
  /** Whether the open review pane would leave the main panel under `MAIN_MIN`. */
  | { type: "crowded"; crowded: boolean };

export const INITIAL_SIDEBAR: SidebarState = { open: true, autoCollapsed: false };

/**
 * The docked sidebar's state: the user toggles it; a crowding pane collapses an open sidebar and
 * reopens it when the pane closes (or the window widens), unless the user toggled it meanwhile.
 */
export function sidebarReducer(state: SidebarState, event: SidebarEvent): SidebarState {
  if (event.type === "toggle") return { open: !state.open, autoCollapsed: false };
  if (event.crowded && state.open) return { open: false, autoCollapsed: true };
  if (!event.crowded && state.autoCollapsed) return { open: true, autoCollapsed: false };
  return state;
}
