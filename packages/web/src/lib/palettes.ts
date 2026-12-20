/**
 * Colour palettes (`docs/design/09-ui-overhaul.md`, "Palettes"), independent of the light / dark
 * theme. Their tokens live in `index.css` (neutral) and `palettes.css`, keyed by `data-palette`;
 * `index.html` sets the saved one on <html> before first paint.
 */
export type Palette =
  | "neutral"
  | "galaxy"
  | "macos"
  | "catppuccin"
  | "tokyo-night"
  | "cursor"
  | "aurora"
  | "sumi"
  | "deco"
  | "volt"
  | "dusk";

export const PALETTES: readonly Palette[] = [
  "neutral",
  "galaxy",
  "macos",
  "catppuccin",
  "tokyo-night",
  "cursor",
  "aurora",
  "sumi",
  "deco",
  "volt",
  "dusk",
];

export const PALETTE_LABEL: Record<Palette, string> = {
  neutral: "Neutral",
  galaxy: "Galaxy",
  macos: "macOS",
  catppuccin: "Catppuccin",
  "tokyo-night": "Tokyo Night",
  cursor: "Cursor",
  aurora: "Aurora",
  sumi: "Sumi",
  deco: "Deco",
  volt: "Volt",
  dusk: "Dusk",
};
