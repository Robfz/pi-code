import { describe, expect, it } from "vitest";
import {
  INITIAL_SIDEBAR,
  MAIN_MIN,
  mainWidth,
  PANE_MAX,
  paneWidth,
  ROOMY_QUERY,
  SIDEBAR_WIDTH,
  type SidebarState,
  STRIP_WIDTH,
  shellStyle,
  sidebarReducer,
} from "./desktop-layout";

describe("paneWidth", () => {
  it("takes half of the room right of the sidebar, less the gaps, at most 640px", () => {
    expect(paneWidth(1280, SIDEBAR_WIDTH)).toBe(492);
    expect(paneWidth(1280, STRIP_WIDTH)).toBe(606);
    expect(paneWidth(1024, STRIP_WIDTH)).toBe(478);
    expect(paneWidth(2560, SIDEBAR_WIDTH)).toBe(PANE_MAX);
    expect(mainWidth(2560, SIDEBAR_WIDTH)).toBe(2560 - SIDEBAR_WIDTH - 16 - PANE_MAX);
  });
});

describe("shellStyle", () => {
  it("hands the sidebar's width, the gap and paneWidth's formula to CSS", () => {
    expect(shellStyle(SIDEBAR_WIDTH)).toEqual({
      "--side-width": "280px",
      "--panel-gap": "8px",
      "--pane-width": "min(640px, (100vw - 296px) / 2)",
    });
    // The formula on a 1280px window, as paneWidth reads it.
    expect(Math.min(640, (1280 - 296) / 2)).toBe(paneWidth(1280, SIDEBAR_WIDTH));
    expect(shellStyle(STRIP_WIDTH)["--pane-width" as never]).toBe("min(640px, (100vw - 68px) / 2)");
  });
});

describe("ROOMY_QUERY", () => {
  it("is the narrowest window whose main panel keeps 560px beside the open sidebar and pane", () => {
    const width = Number(/(\d+)px/.exec(ROOMY_QUERY)?.[1]);
    expect(mainWidth(width, SIDEBAR_WIDTH)).toBe(MAIN_MIN);
    expect(mainWidth(width - 1, SIDEBAR_WIDTH)).toBeLessThan(MAIN_MIN);
    // 1440 is roomy; 1280 and 1024 are not.
    expect(mainWidth(1440, SIDEBAR_WIDTH)).toBeGreaterThanOrEqual(MAIN_MIN);
    expect(mainWidth(1280, SIDEBAR_WIDTH)).toBeLessThan(MAIN_MIN);
  });
});

describe("sidebarReducer", () => {
  const run = (...events: Parameters<typeof sidebarReducer>[1][]): SidebarState =>
    events.reduce(sidebarReducer, INITIAL_SIDEBAR);

  it("toggles on the user's command", () => {
    expect(run({ type: "toggle" })).toEqual({ open: false, autoCollapsed: false });
    expect(run({ type: "toggle" }, { type: "toggle" })).toEqual(INITIAL_SIDEBAR);
  });

  it("collapses for a crowding pane and reopens when it stops crowding", () => {
    expect(run({ type: "crowded", crowded: true })).toEqual({ open: false, autoCollapsed: true });
    expect(run({ type: "crowded", crowded: true }, { type: "crowded", crowded: false })).toEqual(
      INITIAL_SIDEBAR,
    );
  });

  it("leaves a sidebar the user collapsed collapsed, and one the user reopened open", () => {
    expect(
      run(
        { type: "toggle" },
        { type: "crowded", crowded: true },
        { type: "crowded", crowded: false },
      ),
    ).toEqual({ open: false, autoCollapsed: false });
    expect(
      run(
        { type: "crowded", crowded: true },
        { type: "toggle" },
        { type: "crowded", crowded: false },
      ),
    ).toEqual({ open: true, autoCollapsed: false });
  });

  it("stays put while the pane doesn't crowd", () => {
    expect(run({ type: "crowded", crowded: false })).toBe(INITIAL_SIDEBAR);
  });
});
