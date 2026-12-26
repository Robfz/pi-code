/**
 * The repository of a `layout` or `dot-worktrees` conversation (`dev/harness.ts`): a main checkout and its
 * linked worktrees, as the server tells them from other folders (`docs/design/06-worktrees.md`). Its
 * `origin` is a bare repository on the same disk, so the server makes worktrees without a network.
 */
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import { git } from "./review-repo.ts";

export interface Layout {
  main: string;
  /** Where its worktrees are, and new ones go. */
  worktrees: string;
}

/**
 * Turns the repository in `folder` into one with worktrees, with its origin in `originDir`: `folder` holds the
 * checkouts, `main` the main one, or is the main one, with the others beside it in `<folder>.worktrees`.
 */
export function makeLayout(folder: string, originDir: string, isBeside: boolean): Layout {
  const origin = join(originDir, `${basename(folder)}.git`);
  git(originDir, ["clone", "-q", "--bare", folder, origin]);
  rmSync(folder, { recursive: true, force: true });
  const main = isBeside ? folder : join(folder, "main");
  const worktrees = isBeside ? `${folder}.worktrees` : folder;
  mkdirSync(worktrees);
  git(originDir, ["clone", "-q", origin, main]);
  return { main, worktrees };
}

/** Adds the worktree `name`, on a branch of the same name, and returns its folder. */
export function addWorktree({ main, worktrees }: Layout, name: string): string {
  const path = join(worktrees, name);
  git(main, ["worktree", "add", "-q", "-b", name, path, "origin/main"]);
  return path;
}

/** Leaves a file in the worktree that isn't committed, so the server removes it only by force. */
export function makeDirty(worktree: string): void {
  writeFileSync(join(worktree, "draft.md"), "Not committed yet.\n");
}
