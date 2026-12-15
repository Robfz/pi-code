import { describe, expect, it } from "vitest";
import { isApiError } from "../errors.ts";
import { GhError, type GhRunner, parseGithubRemote, viewPr } from "./github.ts";

describe("parseGithubRemote", () => {
  it.each([
    ["git@github.com:octo/repo.git", "octo/repo"],
    ["git@github.com:octo/repo", "octo/repo"],
    ["github.com:octo/repo.git", "octo/repo"],
    ["ssh://git@github.com/octo/repo.git", "octo/repo"],
    ["ssh://git@github.com:22/octo/repo", "octo/repo"],
    ["https://github.com/octo/repo.git", "octo/repo"],
    ["https://github.com/octo/repo", "octo/repo"],
    ["https://github.com/octo/repo/", "octo/repo"],
    ["https://user@github.com/octo/my.repo.git", "octo/my.repo"],
    ["git://github.com/octo/repo.git", "octo/repo"],
  ])("reads %s", (url, repo) => {
    expect(parseGithubRemote(url)).toBe(repo);
  });

  it.each([
    "git@gitlab.com:octo/repo.git",
    "https://github.com/octo",
    "https://github.com/octo/repo/tree/main",
    "https://notgithub.com/octo/repo",
    "/srv/git/repo.git",
  ])("rejects %s", (url) => {
    expect(parseGithubRemote(url)).toBeUndefined();
  });
});

const VIEW = {
  number: 7,
  title: "Add things",
  url: "https://github.com/o/r/pull/7",
  state: "OPEN",
  body: "Body",
  baseRefName: "main",
  headRefName: "feature",
  baseRefOid: "a".repeat(40),
  headRefOid: "b".repeat(40),
};

function failing(stderr: string, missing = false): GhRunner {
  return async () => {
    throw new GhError("gh failed", stderr, missing);
  };
}

async function errorOf(run: Promise<unknown>) {
  try {
    await run;
  } catch (e) {
    if (isApiError(e)) return { code: e.code, message: e.message };
    throw e;
  }
  throw new Error("expected a rejection");
}

describe("viewPr", () => {
  it("asks for the number in the repo", async () => {
    const calls: (readonly string[])[] = [];
    const gh: GhRunner = async (_cwd, args) => {
      calls.push(args);
      return JSON.stringify(VIEW);
    };
    const view = await viewPr(gh, "/cwd", "o/r", 7);
    expect(calls[0]?.slice(0, 5)).toEqual(["pr", "view", "7", "--repo", "o/r"]);
    expect(view).toMatchObject({
      number: 7,
      state: "open",
      body: "Body",
      headRefName: "feature",
      headRefOid: "b".repeat(40),
    });
  });

  it("turns gh failures into clear errors", async () => {
    expect(await errorOf(viewPr(failing("", true), "/", "o/r", 1))).toEqual({
      code: "gh_failed",
      message: "gh (the GitHub CLI) isn't installed or isn't on the PATH",
    });
    expect(
      await errorOf(
        viewPr(
          failing("To get started with GitHub CLI, please run:  gh auth login"),
          "/",
          "o/r",
          1,
        ),
      ),
    ).toMatchObject({ code: "gh_failed", message: expect.stringMatching(/gh auth login/) });
    expect(
      await errorOf(
        viewPr(
          failing("GraphQL: Could not resolve to a PullRequest with the number of 99."),
          "/",
          "o/r",
          99,
        ),
      ),
    ).toMatchObject({ code: "pr_not_found" });
    expect(await errorOf(viewPr(failing("HTTP 502"), "/", "o/r", 1))).toMatchObject({
      code: "gh_failed",
      message: expect.stringMatching(/HTTP 502/),
    });
  });

  it("refuses commit ids that aren't full hex shas", async () => {
    const gh: GhRunner = async () => JSON.stringify({ ...VIEW, headRefOid: "--upload-pack=x" });
    expect(await errorOf(viewPr(gh, "/", "o/r", 7))).toMatchObject({
      code: "gh_failed",
      message: expect.stringMatching(/malformed commit ids/),
    });
  });
});
