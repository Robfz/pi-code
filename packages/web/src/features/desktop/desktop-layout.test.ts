import { describe, expect, it } from "vitest";
import { PANEL_GAP, SIDEBAR_WIDTH, STRIP_WIDTH, shellStyle } from "./desktop-layout";

/** `--pane-width` from `shellStyle(side)` on a `viewport` px window, in px. */
function paneWidth(viewport: number, side: number): number {
  const css = String(shellStyle(side)["--pane-width" as never]);
  const expression = css.replace(/^calc/, "").replaceAll("100vw", String(viewport));
  return Function(`return ${expression.replaceAll("px", "")}`)() as number;
}

/** The main panel's width: the room right of the sidebar less the gaps and the pane. */
function mainWidth(viewport: number, side: number): number {
  return viewport - side - 2 * PANEL_GAP - paneWidth(viewport, side);
}

describe("shellStyle", () => {
  it("hands the sidebar's width, the gap and the pane's width to CSS", () => {
    expect(shellStyle(SIDEBAR_WIDTH)).toEqual({
      "--side-width": "280px",
      "--panel-gap": "8px",
      "--pane-width": "calc(100vw - 296px - (100vw - 296px) / 2)",
    });
    expect(shellStyle(STRIP_WIDTH)["--pane-width" as never]).toBe(
      "calc(100vw - 68px - (100vw - 296px) / 2)",
    );
  });

  it.each([1024, 1280, 1920, 2560])(
    "splits a %ipx window equally beside the docked sidebar",
    (vw) => {
      expect(paneWidth(vw, SIDEBAR_WIDTH)).toBe((vw - SIDEBAR_WIDTH - 2 * PANEL_GAP) / 2);
      expect(mainWidth(vw, SIDEBAR_WIDTH)).toBe(paneWidth(vw, SIDEBAR_WIDTH));
    },
  );

  it.each([1024, 1280, 1920, 2560])("gives the strip's freed width to the pane (%ipx)", (vw) => {
    expect(paneWidth(vw, STRIP_WIDTH)).toBe(mainWidth(vw, STRIP_WIDTH) + 228);
    expect(paneWidth(vw, STRIP_WIDTH)).toBe(
      paneWidth(vw, SIDEBAR_WIDTH) + SIDEBAR_WIDTH - STRIP_WIDTH,
    );
    // The main panel keeps its width whichever way the sidebar is.
    expect(mainWidth(vw, STRIP_WIDTH)).toBe(mainWidth(vw, SIDEBAR_WIDTH));
  });

  it("has no cap: 1280px gives 492px panels, 1920px 812px", () => {
    expect(paneWidth(1280, SIDEBAR_WIDTH)).toBe(492);
    expect(paneWidth(1280, STRIP_WIDTH)).toBe(720);
    expect(paneWidth(1920, SIDEBAR_WIDTH)).toBe(812);
    expect(paneWidth(1920, STRIP_WIDTH)).toBe(1040);
  });
});
