import { describe, expect, it } from "vitest";
import { formatFileBlock } from "./file-blocks.ts";
import { formatPrBlock } from "./testing/pr-blocks.ts";
import { splitUserMessage } from "./user-message.ts";

const SKILL = {
  name: "review",
  location: "/s/SKILL.md",
  content: "References are relative to /s.",
};
const skillBlock = (args: string) =>
  `<skill name="review" location="/s/SKILL.md">\n${SKILL.content}\n</skill>\n\n${args}`;
const FILE = { name: "a.ts", text: "const a = 1;" };
const PR = {
  number: 12,
  title: "Speed up",
  state: "open" as const,
  url: "https://github.com/o/r/pull/12",
  update: false,
  text: "Pull request o/r#12",
};

describe("splitUserMessage", () => {
  it("splits a skill, files and PRs from the text, in that order", () => {
    const text = skillBlock(`${formatFileBlock(FILE)}${formatPrBlock(PR)}Read it`);
    expect(splitUserMessage(text)).toEqual({
      skill: SKILL,
      files: [FILE],
      prs: [PR],
      body: "Read it",
    });
  });

  it("splits each block alone", () => {
    expect(splitUserMessage(`${formatPrBlock(PR)}Read it #12`)).toEqual({
      files: [],
      prs: [PR],
      body: "Read it #12",
    });
    expect(splitUserMessage(skillBlock("args"))).toEqual({
      skill: SKILL,
      files: [],
      prs: [],
      body: "args",
    });
  });

  it("leaves blocks out of order in the text", () => {
    const text = `${formatPrBlock(PR)}${formatFileBlock(FILE)}hi`;
    expect(splitUserMessage(text)).toEqual({
      files: [],
      prs: [PR],
      body: `${formatFileBlock(FILE)}hi`,
    });
    expect(splitUserMessage("hello")).toEqual({ files: [], prs: [], body: "hello" });
  });
});
