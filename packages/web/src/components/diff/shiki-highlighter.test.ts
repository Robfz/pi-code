import { DiffFile, type DiffFileHighlighter, processAST } from "@git-diff-view/react";
import type { Element, Text } from "hast";
import type { ThemedToken } from "shiki";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { type DiffData, loadDiffHighlight, toAST } from "./shiki-highlighter";

/** The texts Shiki tokenised in one task, when the library asked for them. */
const tokenizedNow = vi.hoisted(() => [] as string[]);
/** The texts Shiki tokenised ahead, a slice at a time, and what runs as each starts. */
const tokenizedAhead = vi.hoisted(() => ({ texts: [] as string[], onStart: () => {} }));

vi.mock("@/lib/code-highlighter", async (importOriginal) => {
  const original = await importOriginal<typeof import("@/lib/code-highlighter")>();
  return {
    ...original,
    loadLanguage: async (language: string) => {
      const loaded = await original.loadLanguage(language);
      return (
        loaded && {
          ...loaded,
          tokens: (code: string) => {
            tokenizedNow.push(code);
            return loaded.tokens(code);
          },
        }
      );
    },
    tokenize: (code: string, language: string, signal?: AbortSignal) => {
      tokenizedAhead.texts.push(code);
      tokenizedAhead.onStart();
      return original.tokenize(code, language, signal);
    },
  };
});

beforeEach(() => {
  tokenizedNow.length = 0;
  tokenizedAhead.texts.length = 0;
  tokenizedAhead.onStart = () => {};
});

function data(
  fileName: string | null,
  content: string | null = null,
  hunks: string[] = [],
): DiffData {
  return {
    oldFile: { fileName, content },
    newFile: { fileName, content },
    hunks,
  };
}

async function shikiFor(fileName: string): Promise<DiffFileHighlighter> {
  const highlighter = (await loadDiffHighlight(data(fileName)))?.registerHighlighter;
  if (!highlighter) throw new Error(`no Shiki highlighter for ${fileName}`);
  return highlighter;
}

/**
 * Each line's nodes as `[style, text]`, `null` style for a bare text node, without the empty
 * nodes the library splits off the line breaks.
 */
function lines(raw: string, highlighter: DiffFileHighlighter) {
  const { syntaxFileObject, syntaxFileLineNumber } = processAST(highlighter.getAST(raw));
  return Array.from({ length: syntaxFileLineNumber }, (_, i) =>
    (syntaxFileObject[i + 1]?.nodeList ?? [])
      .filter(({ node }) => node.value)
      .map(({ node, wrapper }) => [
        (wrapper as Element | undefined)?.properties?.style ?? null,
        node.value,
      ]),
  );
}

const token = (content: string, color: string): ThemedToken =>
  ({ content, offset: 0, htmlStyle: { color } }) as ThemedToken;

describe("toAST", () => {
  it("joins runs of a style and whitespace into the span before them", () => {
    const ast = toAST("a. b", [
      [token("a", "red"), token(".", "red"), token(" ", "blue"), token("b", "green")],
    ]);
    const spans = ast.children.map((span) => [
      (span as Element).properties.style,
      ((span as Element).children[0] as Text).value,
    ]);
    expect(spans).toEqual([
      ["color:red", "a. "],
      ["color:green", "b"],
    ]);
  });

  it("keeps the raw text's lines, empty and CRLF ones included", () => {
    const raw = "a\r\n\nb\n";
    const ast = toAST(raw, [[token("a", "red")], [], [token("b", "red")], []]);
    const { syntaxFileObject, syntaxFileLineNumber } = processAST(ast);
    expect(syntaxFileLineNumber).toBe(4);
    expect(Object.values(syntaxFileObject).map((line) => line.value)).toEqual(
      raw.split("\n").map((line, i, all) => (i < all.length - 1 ? `${line}\n` : line)),
    );
  });

  it("keeps a last line's carriage return in Shiki's tokens only", () => {
    const ast = toAST("a\r\nb\r", [[token("a", "red")], [token("b\r", "red")]]);
    const { syntaxFileObject } = processAST(ast);
    expect(Object.values(syntaxFileObject).map((line) => line.value)).toEqual(["a\r\n", "b\r"]);
  });
});

describe("loadDiffHighlight", () => {
  it("highlights a language Shiki bundles with the palette's syntax variables", async () => {
    const highlighter = await shikiFor("src/main.go");
    expect(highlighter.type).toBe("class");
    expect(lines('package main\n\nfunc main() { println("hi") }\n', highlighter)).toEqual([
      [
        ["color:var(--syntax-keyword)", "package "],
        ["color:var(--syntax-type)", "main"],
        [null, "\n"],
      ],
      [[null, "\n"]],
      [
        ["color:var(--syntax-keyword)", "func "],
        ["color:var(--syntax-function)", "main"],
        ["color:var(--syntax-punctuation)", "() { "],
        ["color:var(--syntax-function)", "println"],
        ["color:var(--syntax-punctuation)", "("],
        ["color:var(--syntax-string)", '"hi"'],
        ["color:var(--syntax-punctuation)", ") }"],
        [null, "\n"],
      ],
      [],
    ]);
  });

  it("names a language's highlighters the same, whatever the extension", async () => {
    const ts = await shikiFor("a.ts");
    expect((await shikiFor("b.mts")).name).toBe(ts.name);
    expect((await shikiFor("c.py")).name).not.toBe(ts.name);
  });

  it("tokenises ahead the sides the library highlights, composed ones included", async () => {
    const content = "const full = 1;\nconst side = 2;\n";
    const hunk =
      "--- a.ts\n+++ a.ts\n@@ -1,2 +1,2 @@\n const hunk = 1;\n-let a = 2;\n+let b = 2;\n";
    for (const view of [data("a.ts", content, [hunk]), data("a.ts", null, [hunk])]) {
      const highlighter = (await loadDiffHighlight(view))?.registerHighlighter;
      const { oldFile, newFile, hunks } = view;
      const file = new DiffFile(
        "a.ts",
        oldFile.content ?? "",
        "a.ts",
        newFile.content ?? "",
        hunks,
      );
      file.initRaw();
      file.initSyntax({ registerHighlighter: highlighter });
      expect(file._getHighlighterName()).toBe("pi-code-shiki-typescript");
    }
    expect(tokenizedNow).toEqual([]);
  });

  it("tokenises other texts when the library asks for them", async () => {
    const highlighter = await shikiFor("a.ts");
    expect(lines("let late = 1;", highlighter)[0]?.[0]).toEqual([
      "color:var(--syntax-keyword)",
      "let ",
    ]);
    expect(tokenizedNow).toEqual(["let late = 1;"]);
  });

  it("takes the language from the file's name, without its directories", async () => {
    expect((await shikiFor("src/Makefile")).name).toBe("pi-code-shiki-make");
    expect((await shikiFor("v1.0/Dockerfile")).name).toBe("pi-code-shiki-docker");
  });

  it("stops tokenising once aborted", async () => {
    const controller = new AbortController();
    tokenizedAhead.onStart = () => controller.abort();
    const view: DiffData = {
      oldFile: { fileName: "a.ts", content: "let a = 1;\n" },
      newFile: { fileName: "a.ts", content: "let b = 2;\n" },
      hunks: [],
    };
    await expect(loadDiffHighlight(view, controller.signal)).rejects.toThrow(
      controller.signal.reason,
    );
    expect(tokenizedAhead.texts).toEqual(["let a = 1;\n"]);
  });

  it("leaves a language only lowlight knows to lowlight, and the rest plain", async () => {
    expect(await loadDiffHighlight(data("include/x.h"))).toEqual({});
    expect(await loadDiffHighlight(data("Cargo.lock"))).toBeNull();
    expect(await loadDiffHighlight(data(null))).toBeNull();
  });
});
