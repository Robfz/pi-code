/**
 * The diff view's highlighter (`registerHighlighter` of `@git-diff-view/react`): Shiki, as for
 * markdown code blocks, instead of the library's own highlight.js (through lowlight).
 */

import {
  type DiffAST,
  DiffFile,
  type DiffFileHighlighter,
  getLang,
  highlighter as lowlight,
  processAST,
} from "@git-diff-view/react";
import type { Element, ElementContent, Text } from "hast";
import type { ThemedToken } from "shiki";
import { type LoadedLanguage, loadLanguage, tokenize } from "@/lib/code-highlighter";

/**
 * Lines above which a side stays plain, as with lowlight: Shiki takes up to about 0.1 s a
 * thousand lines to tokenise a side ahead, and the library builds its rows from the tree in one
 * task.
 */
const MAX_LINES = 10_000;

/** What the tree takes from Shiki's tokens. */
type Token = Pick<ThemedToken, "content" | "htmlStyle">;

function styleOf(token: Token): string {
  return Object.entries(token.htmlStyle ?? {})
    .map(([property, value]) => `${property}:${value}`)
    .join(";");
}

/**
 * The tree the library reads a side's highlight from: per line, one span per run of tokens in
 * the same style, and the line breaks of `raw` as text between them. The library colours a text
 * node with its parent's `style`, and leaves a line with over 150 nodes unhighlighted, so the
 * tree is flat and whitespace joins the span before it (its colour doesn't show).
 */
export function toAST(raw: string, tokens: Token[][]): DiffAST {
  const children: ElementContent[] = [];
  const lines = raw.split("\n");
  lines.forEach((line, i) => {
    if (i > 0) children.push({ type: "text", value: "\n" });
    let text: Text | undefined;
    let style = "";
    for (const token of tokens[i] ?? []) {
      const tokenStyle = styleOf(token);
      if (text && (tokenStyle === style || !token.content.trim())) {
        text.value += token.content;
        continue;
      }
      text = { type: "text", value: token.content };
      style = tokenStyle;
      const span: Element = {
        type: "element",
        tagName: "span",
        properties: { style },
        children: [text],
      };
      children.push(span);
    }
    // Shiki drops a CRLF's carriage return, which the library keeps in the line. A last line's
    // "\r" ends no line, and Shiki keeps it.
    if (i < lines.length - 1 && line.endsWith("\r")) children.push({ type: "text", value: "\r" });
  });
  return { type: "root", children };
}

/**
 * A view's highlighter, with the tokens of its sides tokenised ahead; it tokenises any other text
 * when the library asks for it, in one task. Every view's highlighter of a language has the same
 * name: the library reuses a side's highlight from any of them.
 */
function createHighlighter(
  language: LoadedLanguage,
  tokenized: Map<string, Token[][]>,
): DiffFileHighlighter {
  return {
    name: `pi-code-shiki-${language.id}`,
    // The styles are palette variables, the same in light and dark: with "class", the library
    // keeps a side's highlight when the theme changes instead of highlighting it again.
    type: "class",
    maxLineToIgnoreSyntax: MAX_LINES,
    setMaxLineToIgnoreSyntax(lines) {
      this.maxLineToIgnoreSyntax = lines;
    },
    ignoreSyntaxHighlightList: [],
    setIgnoreSyntaxHighlightList(list) {
      this.ignoreSyntaxHighlightList = list;
    },
    getAST(raw) {
      const tokens = tokenized.get(raw) ?? language.tokens(raw);
      // Read once: the library keeps the side's highlight.
      tokenized.delete(raw);
      return toAST(raw, tokens);
    },
    processAST,
    // Both sides highlight as the view's language, whatever their own file names.
    hasRegisteredCurrentLang: () => true,
  };
}

/** What a view shows: its `data` prop. */
export interface DiffData {
  oldFile: { fileName: string | null; content: string | null };
  newFile: { fileName: string | null; content: string | null };
  hunks: string[];
}

/**
 * The texts the library highlights for `data`'s sides: their full texts, or what it composes from
 * the hunks when a side has none.
 */
function sidesOf({ oldFile, newFile, hunks }: DiffData): string[] {
  if (oldFile.content && newFile.content) return [oldFile.content, newFile.content];
  const file = new DiffFile(
    oldFile.fileName ?? "",
    oldFile.content ?? "",
    newFile.fileName ?? "",
    newFile.content ?? "",
    hunks,
  );
  file.initRaw();
  const sides = [file._oldFileContent, file._newFileContent];
  file.clear();
  return sides;
}

/**
 * How the view of `data` highlights, once its language has loaded and its sides are tokenised:
 * with Shiki's `registerHighlighter` for a language Shiki bundles (by the file name's extension,
 * or the whole name, such as `Makefile`), with lowlight (`{}`) for one only lowlight knows (such
 * as `.h`), and not at all (`null`) for the rest, which lowlight would guess by trying all its
 * grammars on the whole file. Rejects with `signal`'s reason once it aborts, tokenising no
 * further.
 */
export async function loadDiffHighlight(
  data: DiffData,
  signal?: AbortSignal,
): Promise<{ registerHighlighter?: DiffFileHighlighter } | null> {
  const name = data.newFile.fileName || data.oldFile.fileName || "";
  const language = await loadLanguage(getLang(name.slice(name.lastIndexOf("/") + 1)));
  signal?.throwIfAborted();
  if (!language) {
    // What the library asks lowlight for: the extension, or the whole path without one.
    const lang = getLang(name);
    return lang && lowlight.hasRegisteredCurrentLang(lang) ? {} : null;
  }
  // A slice at a time (`tokenize`), so the library's highlight, in one task, only builds the tree.
  const tokenized = new Map<string, Token[][]>();
  const sides = new Set(sidesOf(data).filter((raw) => raw && raw.split("\n").length <= MAX_LINES));
  for (const raw of sides) tokenized.set(raw, (await tokenize(raw, language.id, signal)).tokens);
  return { registerHighlighter: createHighlighter(language, tokenized) };
}
