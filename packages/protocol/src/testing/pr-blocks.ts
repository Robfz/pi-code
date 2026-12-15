/** Test helper: writes `<pr>` blocks like the ones existing sessions hold. */

import { escapeAttribute } from "../blocks.ts";
import type { PrBlock } from "../pr-blocks.ts";

/** One `<pr>` block, newline-terminated. */
export function formatPrBlock(block: PrBlock): string {
  const attributes = [
    `number="${block.number}"`,
    `state="${block.state}"`,
    `title="${escapeAttribute(block.title)}"`,
    `url="${escapeAttribute(block.url)}"`,
    ...(block.update ? ['update="true"'] : []),
    `length="${block.text.length}"`,
  ];
  return `<pr ${attributes.join(" ")}>\n${block.text}\n</pr>\n`;
}
