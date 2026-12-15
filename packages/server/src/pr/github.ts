/**
 * GitHub access for PR review (design/10-pr-review.md): parsing `origin` URLs, and the `gh`
 * calls, run directly (no shell) through an injectable runner.
 */
import { execFile } from "node:child_process";
import type { PrState } from "@pi-code/protocol";
import { ApiError } from "../errors.ts";
import { FULL_SHA } from "../git/git.ts";

const GH_TIMEOUT_MS = 30_000;
const MAX_OUTPUT_BYTES = 64 * 1024 * 1024;

export class GhError extends Error {
  override name = "GhError";
  constructor(
    message: string,
    readonly stderr: string,
    /** `gh` isn't installed (or not on the PATH). */
    readonly missing = false,
  ) {
    super(message);
  }
}

/** Runs `gh args` in `cwd`; resolves with stdout, rejects with `GhError`. */
export type GhRunner = (cwd: string, args: readonly string[]) => Promise<string>;

/** The real `gh`, never prompting, with a 30 s timeout. */
export const runGh: GhRunner = (cwd, args) =>
  new Promise((resolve, reject) => {
    const child = execFile(
      "gh",
      args,
      {
        cwd,
        env: {
          ...process.env,
          GH_PROMPT_DISABLED: "1",
          GH_NO_UPDATE_NOTIFIER: "1",
          GIT_TERMINAL_PROMPT: "0",
          NO_COLOR: "1",
        },
        timeout: GH_TIMEOUT_MS,
        maxBuffer: MAX_OUTPUT_BYTES,
      },
      (error, stdout, stderr) => {
        if (error === null) return resolve(stdout);
        const missing = (error as NodeJS.ErrnoException).code === "ENOENT";
        reject(new GhError(`gh ${args[0]} failed: ${error.message}`, stderr, missing));
      },
    );
    // Nothing to read: an open stdin could keep a command waiting for input.
    child.stdin?.end();
  });

const NAME = "[\\w.-]+";

/**
 * `owner/name` of a GitHub remote URL (`git@github.com:o/r.git`, `ssh://git@github.com/o/r`,
 * `https://github.com/o/r.git`, …), else `undefined`.
 */
export function parseGithubRemote(url: string): string | undefined {
  const match = new RegExp(
    `^(?:(?:https?|git|ssh)://(?:[^@/]+@)?github\\.com(?::\\d+)?/|(?:[^@/:]+@)?github\\.com:)(${NAME})/(${NAME}?)(?:\\.git)?/?$`,
    "i",
  ).exec(url.trim());
  return match ? `${match[1]}/${match[2]}` : undefined;
}

export interface PrView {
  number: number;
  title: string;
  url: string;
  state: PrState;
  body: string;
  baseRefName: string;
  headRefName: string;
  baseRefOid: string;
  headRefOid: string;
}

const VIEW_FIELDS = [
  "number",
  "title",
  "url",
  "state",
  "body",
  "baseRefName",
  "headRefName",
  "baseRefOid",
  "headRefOid",
].join(",");

/** A failed `gh` as the API error the user should see. */
function ghFailure(e: unknown, what: string): ApiError {
  if (!(e instanceof GhError)) return new ApiError("gh_failed", `${what} failed: ${String(e)}`);
  if (e.missing) {
    return new ApiError("gh_failed", "gh (the GitHub CLI) isn't installed or isn't on the PATH");
  }
  const stderr = e.stderr.trim();
  if (/gh auth login|not logged in|authentication required/i.test(stderr)) {
    return new ApiError("gh_failed", "gh isn't logged in to GitHub: run `gh auth login`");
  }
  if (/could not resolve to a pullrequest/i.test(stderr)) {
    return new ApiError("pr_not_found", `${what}: no such pull request`);
  }
  return new ApiError("gh_failed", `${what} failed: ${stderr || e.message}`);
}

const str = (value: unknown) => (typeof value === "string" ? value : "");

/**
 * `gh pr view` of PR `number` in `repo`. Throws `pr_not_found` (an issue's number included) or
 * `gh_failed`.
 */
export async function viewPr(
  gh: GhRunner,
  cwd: string,
  repo: string,
  number: number,
): Promise<PrView> {
  const args = ["pr", "view", String(number), "--repo", repo, "--json", VIEW_FIELDS];
  const what = `gh pr view ${number} --repo ${repo}`;
  let data: Record<string, unknown>;
  try {
    data = JSON.parse(await gh(cwd, args)) as Record<string, unknown>;
  } catch (e) {
    throw e instanceof SyntaxError
      ? new ApiError("gh_failed", `${what} returned malformed JSON`)
      : ghFailure(e, what);
  }
  const baseRefOid = str(data.baseRefOid);
  const headRefOid = str(data.headRefOid);
  // They go to git as arguments.
  if (!FULL_SHA.test(baseRefOid) || !FULL_SHA.test(headRefOid)) {
    throw new ApiError("gh_failed", `${what} returned malformed commit ids`);
  }
  const state = str(data.state).toLowerCase();
  return {
    number: Number(data.number),
    title: str(data.title),
    url: str(data.url),
    state: state === "merged" || state === "closed" ? state : "open",
    body: str(data.body),
    baseRefName: str(data.baseRefName),
    headRefName: str(data.headRefName),
    baseRefOid,
    headRefOid,
  };
}
