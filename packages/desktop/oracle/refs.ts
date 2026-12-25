/**
 * Prints, as JSON, the references that the protocol finds in texts and how it writes some:
 * `{ texts: [{ text, lines, prs, numbers }], refs: [{ ref, text }] }`, with places in UTF-16. The texts are
 * those of the protocol's own tests and random ones, `ROUNDS` of them. `tests/oracle.rs` compares.
 */
import { type CodeRef, findCodeRefs, formatCodeRef } from "../../protocol/src/code-refs.ts";
import { findPrRefs, prRefNumbers } from "../../protocol/src/pr-refs.ts";

const SHA = "a".repeat(40);
const TESTED = [
  "@src/app.ts:42",
  "@src/app.ts:40-45",
  '@"my dir/a.ts":40-45',
  "@3f2a9c1:./src/app.ts:40-45",
  "@abc1234:src/a.ts:4",
  "@abc1234:../x.ts:4",
  `@${SHA}:a.ts:1`,
  `@${SHA}a:a.ts:1`,
  '@abc1234:"./my dir/a.ts":2',
  "@abc1234:4",
  "@ABC1234:a.ts:1",
  "@HEAD:a.ts:3",
  "@a:b.ts:4",
  "@/home/me/a.ts:7",
  "@scope/pkg/index.ts:1",
  "@src/a.ts:12:5",
  "@scope/pkg",
  "@someone",
  "@a.ts",
  "a@b.c:25",
  "(@a.ts:3)",
  "src/a.ts:3",
  "@a.ts:12-",
  "@a.ts:5-3",
  "@a.ts:5-5",
  "@a.ts:0",
  "@a.ts:05",
  "@a.ts:1-05",
  "@a.ts:3x",
  "@a.ts:3-x",
  "@:3",
  '@"":3',
  '@"a.ts:3',
  '@"a\nb.ts":3',
  '@"a b.ts" :3',
  "@a`b.ts:3",
  '@a"b.ts:3',
  "@a.ts :3",
  "@a.ts:3 x",
  "see @a.ts:3",
  "see\t@a.ts:3",
  "see\n@a.ts:3",
  "see `@a.ts:3`",
  ...[..."`.,;:!?)]}'\"", " ", "\n"].flatMap((char) => [`@a.ts:3${char}x`, `@a.ts:3-4${char}`]),
  "Look at `@a.ts:3`, then @b.ts:4-5. Also (see @c.ts:6).",
  '@a.ts:1 and @"b c.ts":2-3',
  "@someone @a.ts:2",
  "x@a.ts:1 @b.ts:2",
  "año 🎉 @a.ts:3",
  "#12",
  "look at #7 and (#123), then a#9.",
  "#1 priority",
  "x##4",
  "see #42!",
  "#0 #012 #12a #3_ #x # 5",
  "#5.\n#6-#7",
  "@docs/#12-notes.md:3 and #5",
  "@a.ts:4#9",
  "#1 @x/#2.ts:1 #3 #4 @y/#5.ts:2 @z/#6.ts:3 #7",
  "#2147483647 #2147483648 #99999999999999999999",
  "Compare #8 with #7, then #8",
  `@a.ts:1-${"9".repeat(400)} @a.ts:${"9".repeat(400)}-${"9".repeat(401)}`,
];

const line = (path: string, rev?: string): CodeRef => ({
  path,
  start: 4,
  end: 9,
  ...(rev && { rev }),
});
const PATHS = [
  "src/a.ts",
  "/abs/a.ts",
  "my dir/a.ts",
  "abc1234:a.ts",
  "abc1234",
  "a:3",
  "a:b.ts",
  "a.ts:3-4",
  "a`b.ts",
  "HEAD:a.ts",
  "./src/a.ts",
  "../x.ts",
  "./",
  "ñandú/🎉.ts",
  'a"b.ts',
  "a\nb.ts",
  "a\rb.ts",
  "",
];

/** What references are made of, and what is next to them. */
const PIECES = [
  ...'@@@@###::::--""``//..,;!?)(\'_x 0123456789é🎉',
  " @",
  " #",
  ' @"',
  " @a.ts:3",
  " @src/",
  "./",
  "../",
  "a.ts",
  "a b",
  "abc1234:",
  "ABC1234:",
  `${SHA}:`,
  ":3",
  ":40-45",
  '":7',
  "\n",
  "\r",
  "\t",
  // Spaces to one of the two languages or to both, or what looks like one.
  "\u0085",
  "\u00a0",
  "\u200b",
  "\u2028",
  "\u3000",
  "\ufeff",
];

let seed = 1;
/** An integer below `limit`: the same ones at every run. */
function random(limit: number): number {
  seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
  return Math.floor((seed / 2 ** 32) * limit);
}
const randomText = (length: number) =>
  Array.from({ length: random(length) }, () => PIECES[random(PIECES.length)]).join("");

const rounds = Number(process.env.ROUNDS ?? 20_000);
const texts = [...TESTED, ...Array.from({ length: rounds }, () => randomText(24))];
const refs = [
  ...PATHS.flatMap((path) => [line(path), line(path, "abc1234"), { path, start: 3, end: 3 }]),
  ...Array.from({ length: rounds }, () => line(randomText(8), random(2) ? "3f2a9c1" : undefined)),
];
process.stdout.write(
  JSON.stringify({
    texts: texts.map((text) => ({
      text,
      lines: findCodeRefs(text),
      prs: findPrRefs(text),
      numbers: prRefNumbers(text),
    })),
    refs: refs.map((ref) => ({ ref, text: formatCodeRef(ref) })),
  }),
);
