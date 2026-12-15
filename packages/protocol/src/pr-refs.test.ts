import { describe, expect, it } from "vitest";
import { findCodeRefs } from "./code-refs.ts";
import { findPrRefs, prNumberOfUrl, prRefNumbers } from "./pr-refs.ts";

/** The references in `text`, as `[matched text, number]` pairs. */
const found = (text: string) =>
  findPrRefs(text).map(({ index, length, number }) => [text.slice(index, index + length), number]);

describe("findPrRefs", () => {
  it("finds numbers anywhere, in order", () => {
    expect(found("#12")).toEqual([["#12", 12]]);
    expect(found("look at #7 and (#123), then a#9.")).toEqual([
      ["#7", 7],
      ["#123", 123],
      ["#9", 9],
    ]);
    expect(found("#1 priority")).toEqual([["#1", 1]]);
    expect(found("x##4")).toEqual([["#4", 4]]);
  });

  it("gives the offsets of each match", () => {
    expect(findPrRefs("see #42!")).toEqual([{ number: 42, index: 4, length: 3 }]);
  });

  it("skips zero, leading zeros, and numbers followed by a word character", () => {
    expect(found("#0 #012 #12a #3_ #x # 5")).toEqual([]);
  });

  it("ends at punctuation and line breaks", () => {
    expect(found("#5.\n#6-#7")).toEqual([
      ["#5", 5],
      ["#6", 6],
      ["#7", 7],
    ]);
  });

  it("skips numbers within a line reference", () => {
    expect(found("@docs/#12-notes.md:3 and #5")).toEqual([["#5", 5]]);
    expect(found("@a.ts:4#9")).toEqual([["#9", 9]]);
    expect(found("#1 @x/#2.ts:1 #3 #4 @y/#5.ts:2 @z/#6.ts:3 #7")).toEqual([
      ["#1", 1],
      ["#3", 3],
      ["#4", 4],
      ["#7", 7],
    ]);
    const text = "@docs/#12-notes.md:3 and #5";
    expect(findPrRefs(text, findCodeRefs(text)).map((ref) => ref.number)).toEqual([5]);
  });

  it("skips numbers past GitHub's 32-bit range", () => {
    expect(found("#2147483647 #2147483648 #99999999999999999999")).toEqual([
      ["#2147483647", 2147483647],
    ]);
  });
});

describe("prRefNumbers", () => {
  it("gives each number once, in order", () => {
    expect(prRefNumbers("Compare #8 with #7, then #8")).toEqual([8, 7]);
    expect(prRefNumbers("no refs here")).toEqual([]);
  });
});

describe("prNumberOfUrl", () => {
  it.each([
    ["https://github.com/octo/repo/pull/12", 12],
    ["https://github.com/octo/repo/pull/12/", 12],
    ["https://github.com/octo/repo/pull/12/files", 12],
    ["https://github.com/octo/repo/pull/12?diff=split", 12],
    ["https://github.com/octo/repo/pull/12#discussion_r1", 12],
    ["https://GitHub.com/Octo/Repo/pull/12", 12],
    ["https://github.com/octo/repo/pull/2147483647", 2147483647],
  ])("reads %s", (url, number) => {
    expect(prNumberOfUrl(url, "octo/repo")).toBe(number);
  });

  it.each([
    "https://github.com/other/repo/pull/12",
    "https://github.com/octo/repo-two/pull/12",
    "https://github.com/octo/repo/issues/12",
    "https://github.com/octo/repo/pull/012",
    "https://github.com/octo/repo/pull/12x",
    "https://github.com/octo/repo/pull/2147483648",
    "http://github.com/octo/repo/pull/12",
    "https://github.com.evil/octo/repo/pull/12",
  ])("ignores %s", (url) => {
    expect(prNumberOfUrl(url, "octo/repo")).toBeUndefined();
  });
});
