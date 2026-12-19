import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { PALETTE_LABEL, PALETTES } from "./palettes";

const css = (name: string) => readFileSync(join(import.meta.dirname, "..", name), "utf8");
const indexCss = css("index.css");
const palettesCss = css("palettes.css");

/** The declarations of the first rule whose selector starts with `selector`. */
function block(css: string, selector: string): string {
  const start = css.indexOf(`\n${selector}`);
  if (start < 0) throw new Error(`no rule for ${selector}`);
  return css.slice(start, css.indexOf("}", start));
}

/** A palette's light and dark rules. */
function rules(palette: string): [string, string] {
  if (palette === "neutral") {
    return [
      block(indexCss, ':root,\n[data-palette="neutral"]'),
      block(indexCss, '.dark,\n.dark [data-palette="neutral"]'),
    ];
  }
  return [
    block(palettesCss, `[data-palette="${palette}"] {`),
    block(palettesCss, `:is(.dark[data-palette="${palette}"]`),
  ];
}

const ACCENT_AND_STATUS = [
  "--brand",
  "--brand-foreground",
  "--brand-text",
  "--user-message",
  "--status-input-text",
  "--status-done-text",
  "--status-error-text",
];

describe("palettes", () => {
  it("registers Galaxy, labelled, for Settings", () => {
    expect(PALETTES).toContain("galaxy");
    expect(PALETTE_LABEL.galaxy).toBe("Galaxy");
  });

  it.each(PALETTES)("%s defines the accent family and status text, light and dark", (palette) => {
    for (const rule of rules(palette)) {
      for (const token of ACCENT_AND_STATUS) expect(rule).toContain(`${token}:`);
    }
  });
});
