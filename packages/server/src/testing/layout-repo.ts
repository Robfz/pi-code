/** Test helpers: real git repos in a layout, cloned from a bare `origin`. */
import { execFileSync } from "node:child_process";
import { mkdirSync, rmSync } from "node:fs";
import { join } from "node:path";

const CONFIG = ["user.email=t@example.com", "user.name=t", "init.defaultBranch=main"];

/** Runs `git args` in `cwd` with a fixed identity; returns stdout. */
export function git(cwd: string, ...args: string[]): string {
  return execFileSync("git", [...CONFIG.flatMap((c) => ["-c", c]), ...args], {
    cwd,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
  });
}

export interface LayoutRepo {
  /** Bare repository cloned as `origin`. */
  origin: string;
  /** The container, or the main checkout with `dotWorktrees`. */
  repo: string;
  /** The main checkout, `<repo>/<checkout>`, or `repo` with `dotWorktrees`. */
  main: string;
  /** Where new worktrees go: `repo`, or `<repo>.worktrees` with `dotWorktrees`. */
  worktrees: string;
}

/**
 * A bare `origin` at `<parent>/<name>.git` with one commit on each of `branches` (default
 * `main`; the first is origin's HEAD), cloned into `<parent>/<name>/<checkout>` (default `main`),
 * or with `dotWorktrees` into `<parent>/<name>` beside an empty `<parent>/<name>.worktrees`.
 */
export function makeLayoutRepo(
  parent: string,
  name: string,
  opts: { branches?: string[] } & (
    | { checkout?: string; dotWorktrees?: false }
    | { checkout?: never; dotWorktrees: true }
  ) = {},
): LayoutRepo {
  const branches = opts.branches ?? ["main"];
  const origin = join(parent, `${name}.git`);
  const seed = join(parent, `${name}.seed`);
  mkdirSync(seed, { recursive: true });
  git(parent, "init", "-q", "--bare", origin);
  git(seed, "init", "-q");
  git(seed, "commit", "-q", "--allow-empty", "-m", "init");
  for (const branch of branches) git(seed, "push", "-q", origin, `HEAD:refs/heads/${branch}`);
  git(origin, "symbolic-ref", "HEAD", `refs/heads/${branches[0]}`);
  rmSync(seed, { recursive: true, force: true });
  const repo = join(parent, name);
  if (opts.dotWorktrees) {
    const worktrees = join(parent, `${name}.worktrees`);
    git(parent, "clone", "-q", origin, repo);
    mkdirSync(worktrees);
    return { origin, repo, main: repo, worktrees };
  }
  const main = join(repo, opts.checkout ?? "main");
  mkdirSync(repo, { recursive: true });
  git(repo, "clone", "-q", origin, main);
  return { origin, repo, main, worktrees: repo };
}
