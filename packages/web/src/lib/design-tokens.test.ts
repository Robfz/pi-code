import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { DESKTOP_QUERY } from "./use-media-query";

// jsdom doesn't load stylesheets: class assertions elsewhere pass whatever a token resolves to.
const indexCss = readFileSync(join(import.meta.dirname, "..", "index.css"), "utf8");

/** The custom properties declared in `rule`. */
function tokens(rule: string): Record<string, string> {
  return Object.fromEntries(
    [...rule.matchAll(/^\s*(--[\w-]+):\s*([^;]+);/gm)].map(([, name, value]) => [name, value]),
  );
}

/** The `:root` rule holding the design tokens, and its override at the desktop breakpoint. */
function rules(): { phone: Record<string, string>; desktop: Record<string, string> } {
  const phoneStart = indexCss.indexOf("--fs-micro:");
  const phone = indexCss.slice(
    indexCss.lastIndexOf(":root {", phoneStart),
    indexCss.indexOf("}", phoneStart),
  );
  const media = `@media ${DESKTOP_QUERY} {\n  :root {`;
  const desktopStart = indexCss.indexOf(media);
  if (phoneStart < 0 || desktopStart < 0) throw new Error("design tokens not found");
  const desktop = indexCss.slice(desktopStart, indexCss.indexOf("}", desktopStart));
  return { phone: tokens(phone), desktop: tokens(desktop) };
}

describe("design tokens", () => {
  const { phone, desktop } = rules();

  it("phones: 44px touch targets, 17 / 15 / 13px type", () => {
    expect(phone).toMatchObject({
      "--btn": "44px",
      "--row-1": "44px",
      "--fs-body": "17px",
      "--fs-step": "15px",
      "--fs-meta": "13px",
    });
  });

  it("desktop: 36px rows and buttons, 16 / 14px type, meta unchanged", () => {
    expect(desktop).toMatchObject({
      "--btn": "36px",
      "--row-1": "36px",
      "--fs-body": "16px",
      "--fs-step": "14px",
    });
    expect(desktop["--fs-meta"]).toBeUndefined();
  });

  it("line boxes are multiples of 4, radii only 8 / 12 / 16 / 24", () => {
    for (const [name, value] of Object.entries({ ...phone, ...desktop })) {
      if (name.startsWith("--lh-")) expect(Number.parseFloat(value) % 4, name).toBe(0);
    }
    const radii = Object.keys(phone).filter((name) => /^--r-\d+$/.test(name));
    expect(radii).toEqual(["--r-8", "--r-12", "--r-16", "--r-24"]);
  });
});
