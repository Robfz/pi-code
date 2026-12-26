/**
 * Draws the PWA icons with Node built-ins only (zlib for PNG compression): three left-aligned
 * lines of decreasing length, like text streaming in, the last one fading in from the accent,
 * on a square tile. The `appIcons` plugin in `vite.config.ts` serves them in dev and writes them
 * into the build.
 *
 * - `icons/icon-{192,512}.png`: rounded square with a hairline edge, transparent corners
 *   (purpose "any").
 * - `icons/maskable-{192,512}.png`: full-bleed background, glyph inside the safe zone.
 * - `icons/apple-touch-icon.png` (180): full bleed; iOS rounds it.
 * - `icons/badge-96.png`: the notification badge, the glyph alone in white on transparent.
 * - `favicon.svg`: the same drawing as vector.
 *
 * The desktop client's bundle has the same tile (`renderMacIcon`, `packages/desktop/dev/icon.ts`).
 */

import { deflateSync } from "node:zlib";

type Rgb = readonly [number, number, number];

interface Colors {
  bg: Rgb;
  fg: Rgb;
  /** The line still arriving: starts in this colour and fades into `bg`. */
  accent: Rgb;
  /** The --border hairline composited over `bg`; keeps the tile visible on same-tone surfaces. */
  edge: Rgb;
}

/**
 * --card, --foreground and --border from `src/index.css` for each theme. The accent is the
 * icon's own blue, oklch(0.72 0.14 245) on dark and oklch(0.56 0.17 255) on light.
 */
const VARIANTS = {
  dark: {
    bg: [0x13, 0x13, 0x13],
    fg: [0xe8, 0xe8, 0xe8],
    accent: [0x4d, 0xac, 0xf6],
    edge: [0x2f, 0x2f, 0x2f],
  },
  light: {
    bg: [0xf6, 0xf6, 0xf6],
    fg: [0x18, 0x18, 0x18],
    accent: [0x1a, 0x73, 0xd5],
    edge: [0xe0, 0xe0, 0xe0],
  },
} satisfies Record<string, Colors>;

export type IconVariant = keyof typeof VARIANTS;

export function isIconVariant(value: string): value is IconVariant {
  return Object.hasOwn(VARIANTS, value);
}

export const ICON_VARIANTS = Object.keys(VARIANTS) as IconVariant[];

const RADIUS = 22; // background corner radius
const EDGE_WIDTH = 1;

/**
 * Glyph in a 100×100 design space: horizontal strokes 11 wide with round caps, centred on the
 * tile. The last line fades from the accent into the background between FADE_FROM and FADE_TO.
 */
const STROKE = 11;
const LINES: readonly { x1: number; x2: number; y: number }[] = [
  { x1: 25, x2: 75, y: 32 },
  { x1: 25, x2: 62, y: 50 },
  { x1: 25, x2: 52, y: 68 },
];
const LAST = LINES.length - 1;
const FADE_FROM = 25;
const FADE_TO = 50;

/** Index of the line covering (x, y), or -1. */
function lineAt(x: number, y: number): number {
  return LINES.findIndex(
    (l) => Math.hypot(x - Math.min(Math.max(x, l.x1), l.x2), y - l.y) <= STROKE / 2,
  );
}

/** How far the last line has faded at `x`: 0 at FADE_FROM, 1 from FADE_TO. */
function fadeAt(x: number): number {
  return Math.min(Math.max((x - FADE_FROM) / (FADE_TO - FADE_FROM), 0), 1);
}

function glyphColor(x: number, line: number, { fg, accent, bg }: Colors): Rgb {
  if (line !== LAST) return fg;
  const t = fadeAt(x);
  const channel = (i: 0 | 1 | 2) => accent[i] + (bg[i] - accent[i]) * t;
  return [channel(0), channel(1), channel(2)];
}

// ---------------------------------------------------------------------------
// Rasterizer: 4×4 supersampling over shape tests.

/** Inside a rounded rectangle? */
function inRoundedRect(
  px: number,
  py: number,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number,
): boolean {
  if (px < x || py < y || px > x + w || py > y + h) return false;
  const cx = Math.min(Math.max(px, x + r), x + w - r);
  const cy = Math.min(Math.max(py, y + r), y + h - r);
  return (px - cx) ** 2 + (py - cy) ** 2 <= r * r;
}

/**
 * @param size   output pixels
 * @param rounded  rounded tile with a hairline edge (false = full-bleed square)
 * @param scale    glyph scale around the center (maskable icons shrink into the safe zone)
 */
function render(
  size: number,
  { rounded, scale }: { rounded: boolean; scale: number },
  colors: Colors,
): Uint8Array {
  const SS = 4;
  const rgba = new Uint8Array(size * size * 4);
  const unit = 100 / size;
  const inner = 100 - 2 * EDGE_WIDTH;

  for (let py = 0; py < size; py++) {
    for (let px = 0; px < size; px++) {
      let a = 0;
      let r = 0;
      let g = 0;
      let b = 0;
      for (let sy = 0; sy < SS; sy++) {
        for (let sx = 0; sx < SS; sx++) {
          const x = (px + (sx + 0.5) / SS) * unit;
          const y = (py + (sy + 0.5) / SS) * unit;
          if (rounded && !inRoundedRect(x, y, 0, 0, 100, 100, RADIUS)) continue;
          // Sample the glyph in its unscaled design space.
          const gx = 50 + (x - 50) / scale;
          const gy = 50 + (y - 50) / scale;
          let color = colors.bg;
          const line = lineAt(gx, gy);
          if (line >= 0) color = glyphColor(gx, line, colors);
          else if (
            rounded &&
            !inRoundedRect(x, y, EDGE_WIDTH, EDGE_WIDTH, inner, inner, RADIUS - EDGE_WIDTH)
          )
            color = colors.edge;
          a++;
          r += color[0];
          g += color[1];
          b += color[2];
        }
      }
      const i = (py * size + px) * 4;
      if (a > 0) {
        rgba[i] = Math.round(r / a);
        rgba[i + 1] = Math.round(g / a);
        rgba[i + 2] = Math.round(b / a);
      }
      rgba[i + 3] = Math.round((a / (SS * SS)) * 255);
    }
  }
  return rgba;
}

/**
 * The notification badge: Android draws it from its alpha alone, so the glyph is white on
 * transparent, the last line fading out in alpha, scaled up to read at status-bar size.
 */
const BADGE_SCALE = 1.3;

function renderBadge(size: number): Uint8Array {
  const SS = 4;
  const rgba = new Uint8Array(size * size * 4).fill(255);
  const unit = 100 / size;
  for (let py = 0; py < size; py++) {
    for (let px = 0; px < size; px++) {
      let coverage = 0;
      for (let sy = 0; sy < SS; sy++) {
        for (let sx = 0; sx < SS; sx++) {
          const gx = 50 + ((px + (sx + 0.5) / SS) * unit - 50) / BADGE_SCALE;
          const gy = 50 + ((py + (sy + 0.5) / SS) * unit - 50) / BADGE_SCALE;
          const line = lineAt(gx, gy);
          if (line >= 0) coverage += line === LAST ? 1 - fadeAt(gx) : 1;
        }
      }
      rgba[(py * size + px) * 4 + 3] = Math.round((coverage / (SS * SS)) * 255);
    }
  }
  return rgba;
}

// ---------------------------------------------------------------------------
// PNG encoder (RGBA, 8-bit, filter 0).

const CRC_TABLE = new Uint32Array(256).map((_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});

function crc32(bytes: Uint8Array): number {
  let c = 0xffffffff;
  for (const byte of bytes) c = (CRC_TABLE[(c ^ byte) & 0xff] as number) ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

function chunk(type: string, data: Buffer): Buffer {
  const out = Buffer.alloc(12 + data.length);
  out.writeUInt32BE(data.length, 0);
  out.write(type, 4, "ascii");
  data.copy(out, 8);
  out.writeUInt32BE(crc32(out.subarray(4, 8 + data.length)), 8 + data.length);
  return out;
}

function encodePng(size: number, rgba: Uint8Array): Buffer {
  const header = Buffer.alloc(13);
  header.writeUInt32BE(size, 0);
  header.writeUInt32BE(size, 4);
  header[8] = 8; // bit depth
  header[9] = 6; // RGBA
  const raw = Buffer.alloc(size * (size * 4 + 1));
  for (let y = 0; y < size; y++) {
    raw[y * (size * 4 + 1)] = 0;
    Buffer.from(rgba.buffer, y * size * 4, size * 4).copy(raw, y * (size * 4 + 1) + 1);
  }
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", header),
    chunk("IDAT", deflateSync(raw, { level: 9 })),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

// ---------------------------------------------------------------------------

function svg({ bg, fg, accent, edge }: Colors): string {
  const hex = (c: Rgb) => `#${c.map((v) => Math.round(v).toString(16).padStart(2, "0")).join("")}`;
  const half = EDGE_WIDTH / 2;
  const path = ({ x1, x2, y }: (typeof LINES)[number]) => `M${x1} ${y}H${x2}`;
  const glyph =
    `<path d="${LINES.slice(0, LAST).map(path).join("")}" stroke="${hex(fg)}"/>` +
    `<path d="${LINES.slice(LAST).map(path).join("")}" stroke="url(#fade)"/>`;
  return (
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><title>Pi Code</title>` +
    `<defs><linearGradient id="fade" gradientUnits="userSpaceOnUse" x1="${FADE_FROM}" y1="0" x2="${FADE_TO}" y2="0">` +
    `<stop offset="0" stop-color="${hex(accent)}"/><stop offset="1" stop-color="${hex(accent)}" stop-opacity="0"/></linearGradient></defs>` +
    `<rect x="${half}" y="${half}" width="${100 - EDGE_WIDTH}" height="${100 - EDGE_WIDTH}" rx="${RADIUS - half}" fill="${hex(bg)}" stroke="${hex(edge)}" stroke-width="${EDGE_WIDTH}"/>` +
    `<g fill="none" stroke-width="${STROKE}" stroke-linecap="round">${glyph}</g></svg>\n`
  );
}

const PNGS = [
  { fileName: "icons/icon-192.png", size: 192, rounded: true, scale: 1 },
  { fileName: "icons/icon-512.png", size: 512, rounded: true, scale: 1 },
  // Maskable safe zone: a centered circle of 80% diameter. The glyph's farthest point is ~36
  // units from the center, so 0.8 keeps it well inside.
  { fileName: "icons/maskable-192.png", size: 192, rounded: false, scale: 0.8 },
  { fileName: "icons/maskable-512.png", size: 512, rounded: false, scale: 0.8 },
  { fileName: "icons/apple-touch-icon.png", size: 180, rounded: false, scale: 0.9 },
];

/** Every icon file of a variant, keyed by its path in the build (no leading slash). */
export function renderAppIcons(variant: IconVariant): Map<string, Uint8Array | string> {
  const colors = VARIANTS[variant];
  const files = new Map<string, Uint8Array | string>();
  for (const { fileName, size, rounded, scale } of PNGS) {
    files.set(fileName, encodePng(size, render(size, { rounded, scale }, colors)));
  }
  files.set("icons/badge-96.png", encodePng(96, renderBadge(96)));
  files.set("favicon.svg", svg(colors));
  return files;
}

/** The margin around the tile in a macOS icon, of its size: Apple's grid has 100 of 1024 on each side. */
const MAC_MARGIN = 100 / 1024;

/** The icon of a macOS app as a PNG: the rounded tile with the margin that the Dock expects. */
export function renderMacIcon(variant: IconVariant, size: number): Uint8Array {
  const margin = Math.round(size * MAC_MARGIN);
  const tileSize = size - 2 * margin;
  const tile = render(tileSize, { rounded: true, scale: 1 }, VARIANTS[variant]);
  const rgba = new Uint8Array(size * size * 4);
  for (let y = 0; y < tileSize; y++) {
    const row = tile.subarray(y * tileSize * 4, (y + 1) * tileSize * 4);
    rgba.set(row, ((y + margin) * size + margin) * 4);
  }
  return encodePng(size, rgba);
}
