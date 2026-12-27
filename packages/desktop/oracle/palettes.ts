/**
 * Prints the web client's palettes with the colours that `src/palettes.rs` reads, as sRGB:
 *
 *   node oracle/palettes.ts > src/palettes.json
 *
 * `tests/oracle.rs` checks that the file is what this prints.
 */
import { readFileSync } from "node:fs";
import { PALETTE_LABEL, PALETTES } from "../../web/src/lib/palettes.ts";

/** Those that are only on the web. */
const LEFT_OUT = ["galaxy"];

const TOKENS = [
  "background",
  "surface-side",
  "foreground",
  "card",
  "popover",
  "popover-foreground",
  "primary",
  "primary-foreground",
  "secondary",
  "secondary-foreground",
  "muted",
  "muted-foreground",
  "accent",
  "accent-foreground",
  "destructive",
  "border",
  "input",
  "ring",
  "sidebar",
  "sidebar-foreground",
  "brand",
  "brand-text",
  "user-message",
  "chip",
  "subtle-foreground",
  "faint-foreground",
  "link",
  "status-input",
  "status-input-text",
  "status-done",
  "status-done-text",
  "status-error-text",
  "ultraspawn",
  "scrollbar-thumb",
  "syntax-fg",
  "syntax-keyword",
  "syntax-string",
  "syntax-function",
  "syntax-comment",
  "syntax-number",
  "syntax-property",
  "syntax-variable",
  "syntax-type",
  "syntax-punctuation",
];

const css = (name: string) =>
  readFileSync(new URL(`../../web/src/${name}`, import.meta.url), "utf8");
const indexCss = css("index.css");
const palettesCss = css("palettes.css");

/** The first rule whose selector starts with `selector`. */
function rule(css: string, selector: string): string {
  const start = css.indexOf(`\n${selector}`);
  if (start < 0) throw new Error(`no rule for ${selector}`);
  return css.slice(start, css.indexOf("}", start));
}

function value(rule: string, token: string): string {
  const declared = new RegExp(`\\s--${token}:\\s*([^;]+);`).exec(rule)?.[1]?.trim();
  if (declared === undefined) throw new Error(`--${token} isn't declared in${rule.slice(0, 60)}`);
  const reference = /^var\(--([\w-]+)\)$/.exec(declared)?.[1];
  return reference ? value(rule, reference) : declared;
}

const byte = (part: number) =>
  Math.round(Math.min(1, Math.max(0, part)) * 255)
    .toString(16)
    .padStart(2, "0");

/** `#rrggbb`, or `#rrggbbaa` of a translucent colour. What sRGB doesn't have is cut to what it has. */
function hex(color: string): string {
  if (/^#([\da-f]{6}|[\da-f]{8})$/.test(color)) return color;
  const parts = /^oklch\(([\d.]+) ([\d.]+) ([\d.]+)(?: \/ ([\d.]+))?\)$/.exec(color);
  if (!parts) throw new Error(`can't read ${color}`);
  const [L, C, H, alpha = 1] = parts
    .slice(1)
    .filter((part) => part !== undefined)
    .map(Number) as [number, number, number, number?];
  const a = C * Math.cos((H * Math.PI) / 180);
  const b = C * Math.sin((H * Math.PI) / 180);
  const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
  const rgb = [
    4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
    -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
  ].map((c) => (c <= 0.0031308 ? 12.92 * c : 1.055 * c ** (1 / 2.4) - 0.055));
  return `#${rgb.map(byte).join("")}${alpha < 1 ? byte(alpha) : ""}`;
}

const colors = (rule: string) =>
  Object.fromEntries(TOKENS.map((token) => [token, hex(value(rule, token))]));

const palettes = PALETTES.filter((palette) => !LEFT_OUT.includes(palette)).map((palette) => {
  const isNeutral = palette === "neutral";
  const [light, dark] = isNeutral
    ? [
        rule(indexCss, ':root,\n[data-palette="neutral"] {'),
        rule(indexCss, '.dark,\n.dark [data-palette="neutral"] {'),
      ]
    : [
        rule(palettesCss, `[data-palette="${palette}"] {`),
        rule(palettesCss, `:is(.dark[data-palette="${palette}"]`),
      ];
  return { id: palette, label: PALETTE_LABEL[palette], light: colors(light), dark: colors(dark) };
});
process.stdout.write(`${JSON.stringify(palettes, null, 2)}\n`);
