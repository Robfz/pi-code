/**
 * Draws the app's icon, the web client's, as the folder of PNGs that `iconutil` makes an .icns of.
 *
 *   node dev/icon.ts <folder>.iconset
 */

import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { renderMacIcon } from "../../web/scripts/app-icons.ts";

const [folder] = process.argv.slice(2);
if (folder === undefined) throw new Error("usage: node dev/icon.ts <folder>.iconset");

mkdirSync(folder, { recursive: true });
for (const size of [16, 32, 128, 256, 512]) {
  writeFileSync(join(folder, `icon_${size}x${size}.png`), renderMacIcon("dark", size));
  writeFileSync(join(folder, `icon_${size}x${size}@2x.png`), renderMacIcon("dark", size * 2));
}
