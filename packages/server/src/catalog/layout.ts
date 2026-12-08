/**
 * A folder's place in a layout repo, from files only (design/06-worktrees.md, "Layout identity"):
 * a container holding `main` (or `master`) and its worktrees, or a checkout `X` with its worktrees
 * in a sibling `X.worktrees` folder.
 */
import { lstatSync, readFileSync, statSync } from "node:fs";
import { basename, dirname, isAbsolute, join, resolve } from "node:path";
import type { RepoLayout } from "@pi-code/protocol";
import { findGitDir } from "../git/branches.ts";

const MAIN_NAMES = ["main", "master"] as const;
const WORKTREES_SUFFIX = ".worktrees";

export function isDirectory(path: string): boolean {
  try {
    return statSync(path, { throwIfNoEntry: false })?.isDirectory() ?? false;
  } catch {
    return false;
  }
}

/**
 * The main checkout of the container `repo`: its `main` or `master` folder holding a `.git`
 * directory, with `repo` outside any git work tree. `undefined` when neither or both qualify.
 */
function containerMainIn(repo: string): string | undefined {
  const found = MAIN_NAMES.map((name) => join(repo, name)).filter((m) =>
    isDirectory(join(m, ".git")),
  );
  if (found.length !== 1 || findGitDir(repo) !== undefined) return undefined;
  return found[0];
}

/**
 * Whether `path` is a directory and not a symlink. pi-code records a worktree created through a
 * symlinked `X.worktrees` under the link's target, where it can't be placed once deleted.
 */
function isRealDirectory(path: string): boolean {
  try {
    return lstatSync(path, { throwIfNoEntry: false })?.isDirectory() ?? false;
  } catch {
    return false;
  }
}

/** What makes a folder a layout repo, for error messages. */
export const LAYOUT_REPO_RULES =
  "a folder holding its main checkout (`main` or `master`), or a checkout `X` beside an `X.worktrees` folder (not a symlink)";

function containerLayout(container: string, main: string): Omit<RepoLayout, "role"> {
  return { repo: container, main, worktrees: container };
}

/** The `X.worktrees` folder beside the checkout `X`. */
function worktreesBeside(checkout: string): string {
  return join(dirname(checkout), `${basename(checkout)}${WORKTREES_SUFFIX}`);
}

/**
 * The repo and worktrees folder of the main checkout `m`, or `undefined` when `m` isn't one. The
 * container rule wins over the `X.worktrees` one. `hasGitDir`: whether `m/.git` is a directory,
 * when the caller already knows.
 */
function mainCheckoutLayout(m: string, hasGitDir?: boolean): Omit<RepoLayout, "role"> | undefined {
  const container = dirname(m);
  if (containerMainIn(container) === m) return containerLayout(container, m);
  const worktrees = worktreesBeside(m);
  return (hasGitDir ?? isDirectory(join(m, ".git"))) && isRealDirectory(worktrees)
    ? { repo: m, main: m, worktrees }
    : undefined;
}

/** The main checkout of the layout repo `repo` (`RepoLayout.repo`), or `undefined`. */
export function mainOf(repo: string): string | undefined {
  return containerMainIn(repo) ?? (mainCheckoutLayout(repo)?.repo === repo ? repo : undefined);
}

/**
 * The checkout owning the common git dir of the linked worktree at `path`: `<g>/commondir` of
 * the `gitdir: <g>` in `path/.git`, when that common dir is named `.git`. `undefined` for
 * submodules (no `commondir`), bare repos and anything unreadable.
 */
function commonCheckoutOf(path: string): string | undefined {
  const dotGit = join(path, ".git");
  if (!statSync(dotGit, { throwIfNoEntry: false })?.isFile()) return undefined;
  const gitDir = /^gitdir:\s*(.+?)\s*$/m.exec(readFileSync(dotGit, "utf8"))?.[1];
  if (gitDir === undefined) return undefined;
  const g = resolve(path, gitDir);
  let commonDir: string;
  try {
    commonDir = resolve(g, readFileSync(join(g, "commondir"), "utf8").trim());
  } catch {
    return undefined;
  }
  return basename(commonDir) === ".git" ? dirname(commonDir) : undefined;
}

/** The layout of the missing folder `path`, from its parent's. */
function missingWorktreeLayout(path: string): RepoLayout | undefined {
  const parent = dirname(path);
  const main = containerMainIn(parent);
  if (main !== undefined) {
    return { ...containerLayout(parent, main), role: "worktree", missing: true };
  }
  const name = basename(parent);
  if (!name.endsWith(WORKTREES_SUFFIX)) return undefined;
  const layout = mainCheckoutLayout(join(dirname(parent), name.slice(0, -WORKTREES_SUFFIX.length)));
  return layout?.worktrees === parent ? { ...layout, role: "worktree", missing: true } : undefined;
}

/** `cwd`'s layout (absolute path), or `undefined` outside a layout repo. Never throws. */
export function layoutOf(cwd: string): RepoLayout | undefined {
  if (!isAbsolute(cwd)) return undefined;
  try {
    const dotGit = statSync(join(cwd, ".git"), { throwIfNoEntry: false });
    if (dotGit?.isDirectory()) {
      const layout = mainCheckoutLayout(cwd, true);
      return layout && { ...layout, role: "main" };
    }
    if (dotGit?.isFile()) {
      const m = commonCheckoutOf(cwd);
      const layout = m === undefined ? undefined : mainCheckoutLayout(m);
      return layout && { ...layout, role: "worktree" };
    }
    if (statSync(cwd, { throwIfNoEntry: false }) !== undefined) {
      const main = containerMainIn(cwd);
      return main !== undefined ? { ...containerLayout(cwd, main), role: "container" } : undefined;
    }
    return missingWorktreeLayout(cwd);
  } catch {
    return undefined;
  }
}
