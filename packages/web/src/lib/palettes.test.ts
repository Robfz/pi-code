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

/** The declared value of `token` in `rule`, `var()` references to the same rule resolved. */
function value(rule: string, token: string): string {
  const declared = new RegExp(`\\s${token}:\\s*([^;]+);`).exec(rule)?.[1];
  if (declared === undefined) throw new Error(`${token} not declared`);
  const reference = /^var\((--[\w-]+)\)$/.exec(declared.trim())?.[1];
  return reference ? value(rule, reference) : declared.trim();
}

type Lab = [number, number, number];

const toLinear = (c: number) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
const fromLinear = (c: number) => (c <= 0.0031308 ? 12.92 * c : 1.055 * c ** (1 / 2.4) - 0.055);

/** OKLab of an `oklch(L C H)` or `#rrggbb` colour. */
function oklab(color: string): Lab {
  const lch = /^oklch\(([\d.]+) ([\d.]+) ([\d.]+)\)$/.exec(color);
  if (lch) {
    const [l, c, h] = lch.slice(1).map(Number) as [number, number, number];
    const rad = (h * Math.PI) / 180;
    return [l, c * Math.cos(rad), c * Math.sin(rad)];
  }
  const hex = /^#([\da-f]{2})([\da-f]{2})([\da-f]{2})$/i.exec(color);
  if (!hex) throw new Error(`unsupported colour ${color}`);
  const [r, g, b] = hex.slice(1).map((part) => toLinear(Number.parseInt(part, 16) / 255)) as Lab;
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  return [
    0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
    1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
    0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
  ];
}

/** WCAG relative luminance of an OKLab colour, clamped into sRGB. */
function luminance([L, a, b]: Lab): number {
  const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
  const rgb = [
    4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
    -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
  ].map((c) => toLinear(fromLinear(Math.min(1, Math.max(0, c)))));
  const [r, g, bl] = rgb as Lab;
  return 0.2126 * r + 0.7152 * g + 0.0722 * bl;
}

function contrast(a: Lab, b: Lab): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x) as [number, number];
  return (hi + 0.05) / (lo + 0.05);
}

/**
 * `--fill` as `index.css` derives it, the foreground over the page (4% light, 7% dark), unless the
 * palette sets its own.
 */
function fill(rule: string, dark: boolean): Lab {
  if (/\s--fill:/.test(rule)) return oklab(value(rule, "--fill"));
  const [fg, bg] = [oklab(value(rule, "--foreground")), oklab(value(rule, "--background"))];
  const p = dark ? 0.07 : 0.04;
  return fg.map((c, i) => c * p + (bg[i] as number) * (1 - p)) as Lab;
}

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

  it.each(PALETTES)(
    "%s's accent and status text reach 4.5:1 on the page, cards and fill",
    (palette) => {
      rules(palette).forEach((rule, mode) => {
        const surfaces: [string, Lab][] = [
          ["page", oklab(value(rule, "--background"))],
          ["card", oklab(value(rule, "--card"))],
          ["fill", fill(rule, mode === 1)],
        ];
        for (const token of ACCENT_AND_STATUS.filter((t) => t.endsWith("-text"))) {
          const text = oklab(value(rule, token));
          for (const [name, surface] of surfaces) {
            const label = `${palette} ${mode === 1 ? "dark" : "light"} ${token} on ${name}`;
            expect(contrast(text, surface), label).toBeGreaterThanOrEqual(4.5);
          }
        }
      });
    },
  );
});
