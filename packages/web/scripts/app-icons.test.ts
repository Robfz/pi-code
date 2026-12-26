import { inflateSync } from "node:zlib";
import { describe, expect, it } from "vitest";
import { ICON_VARIANTS, renderAppIcons, renderMacIcon } from "./app-icons";

/** The alpha channel of an 8-bit RGBA PNG with filter 0 on every row, as `encodePng` writes. */
function alphaOf(png: Uint8Array): { size: number; alpha: (x: number, y: number) => number } {
  const bytes = Buffer.from(png);
  const size = bytes.readUInt32BE(16);
  const chunks: Buffer[] = [];
  for (let at = 8; at < bytes.length; ) {
    const length = bytes.readUInt32BE(at);
    if (bytes.toString("ascii", at + 4, at + 8) === "IDAT") {
      chunks.push(bytes.subarray(at + 8, at + 8 + length));
    }
    at += 12 + length;
  }
  const raw = inflateSync(Buffer.concat(chunks));
  return { size, alpha: (x, y) => raw[y * (size * 4 + 1) + 1 + x * 4 + 3] as number };
}

describe("notification badge", () => {
  it.each(ICON_VARIANTS)("is the glyph on transparent (%s)", (variant) => {
    const badge = renderAppIcons(variant).get("icons/badge-96.png");
    if (badge === undefined || typeof badge === "string") throw new Error("no badge PNG");
    const { size, alpha } = alphaOf(badge);
    expect(size).toBe(96);
    // Corners and the bottom middle are clear; the first line's middle (row 26) is opaque.
    for (const [x, y] of [
      [0, 0],
      [95, 0],
      [0, 95],
      [95, 95],
      [48, 90],
    ] as const) {
      expect(alpha(x, y)).toBe(0);
    }
    expect(alpha(48, 26)).toBe(255);
  });
});

describe("macOS icon", () => {
  it.each([16, 1024])("is the tile inside a clear margin (%i px)", (px) => {
    const { size, alpha } = alphaOf(renderMacIcon("dark", px));
    expect(size).toBe(px);
    const margin = Math.round((px * 100) / 1024);
    const middle = px / 2;
    for (const edge of [margin - 1, px - margin]) {
      expect(alpha(edge, middle)).toBe(0);
      expect(alpha(middle, edge)).toBe(0);
    }
    for (const edge of [margin, px - margin - 1]) {
      expect(alpha(edge, middle)).toBe(255);
      expect(alpha(middle, edge)).toBe(255);
    }
  });
});
