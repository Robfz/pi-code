/**
 * Git diff and status for an agent's cwd (design/01-server.md, "Git"), its `origin` remote's
 * GitHub repo, and `runGit`, which runs `git` directly (no shell) with a timeout (10 s by
 * default).
 */
import { spawn } from "node:child_process";
import { lstat } from "node:fs/promises";
import { join } from "node:path";
import type { GitDiffResponse, GitFileDiff, GitStatus } from "@pi-code/protocol";
import { ApiError } from "../errors.ts";

/** Git's well-known empty tree: the diff base of a repository without commits. */
const EMPTY_TREE = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

/** Files larger than this are listed without a patch. */
export const MAX_PATCH_BYTES = 1024 * 1024;

const DEFAULT_TIMEOUT_MS = 10_000;
const MAX_OUTPUT_BYTES = 64 * 1024 * 1024;
/** Concurrent per-file `git diff` runs, for untracked files and for the per-file fallback. */
export const FILE_DIFF_CONCURRENCY = 8;

export class GitError extends Error {
  override name = "GitError";
  constructor(
    message: string,
    readonly code: number | null,
    readonly stderr: string,
  ) {
    super(message);
  }
}

/** A failed `git args` as `git_failed`, with git's stderr in the message. */
export function gitFailed(args: readonly string[], e: unknown): ApiError {
  const detail = e instanceof GitError ? e.stderr.trim() || e.message : String(e);
  return new ApiError("git_failed", `git ${args.join(" ")} failed: ${detail}`);
}

interface GitResult {
  code: number;
  stdout: string;
  stderr: string;
}

export interface RunGitOptions {
  /** Exit codes that resolve (default `[0]`). */
  okCodes?: readonly number[];
  /** Default 10 s. */
  timeoutMs?: number;
  /** Added to the server's environment. */
  env?: Record<string, string>;
  /** Written to stdin, which is otherwise empty. */
  input?: string;
}

/**
 * Runs `git args` in `cwd`. Resolves for exit codes in `okCodes`, rejects with `GitError`
 * otherwise, after `timeoutMs`, or when the output exceeds `MAX_OUTPUT_BYTES`.
 */
export function runGit(
  cwd: string,
  args: readonly string[],
  opts: RunGitOptions = {},
): Promise<GitResult> {
  const okCodes = opts.okCodes ?? [0];
  return new Promise((resolve, reject) => {
    const child = spawn("git", ["-c", "core.quotepath=off", ...args], {
      cwd,
      env: {
        ...process.env,
        ...opts.env,
        GIT_OPTIONAL_LOCKS: "0",
        GIT_TERMINAL_PROMPT: "0",
        GIT_PAGER: "cat",
        LC_ALL: "C",
      },
      stdio: ["pipe", "pipe", "pipe"],
    });
    // A git that exits before reading all of its input fails the write with EPIPE; its exit
    // code tells what happened.
    child.stdin.on("error", () => {});
    child.stdin.end(opts.input);
    const out: Buffer[] = [];
    const err: Buffer[] = [];
    let size = 0;
    let failure: GitError | undefined;
    const fail = (message: string) => {
      failure ??= new GitError(message, null, "");
      child.kill("SIGKILL");
    };
    const timer = setTimeout(
      () => fail(`git ${args[0]} timed out`),
      opts.timeoutMs ?? DEFAULT_TIMEOUT_MS,
    );
    child.stdout.on("data", (chunk: Buffer) => {
      size += chunk.length;
      if (size > MAX_OUTPUT_BYTES) fail(`git ${args[0]} output too large`);
      else out.push(chunk);
    });
    child.stderr.on("data", (chunk: Buffer) => {
      if (err.length < 64) err.push(chunk);
    });
    child.on("error", (e) => {
      clearTimeout(timer);
      reject(new GitError(`git failed to start: ${e.message}`, null, ""));
    });
    child.on("close", (code) => {
      clearTimeout(timer);
      const stderr = Buffer.concat(err).toString("utf8");
      if (failure) return reject(failure);
      if (code === null || !okCodes.includes(code)) {
        return reject(
          new GitError(`git ${args[0]} exited with ${code}: ${stderr.trim()}`, code, stderr),
        );
      }
      resolve({ code, stdout: Buffer.concat(out).toString("utf8"), stderr });
    });
  });
}

/** The work tree's top-level directory, or `null` when `cwd` isn't inside a git work tree. */
export async function gitTopLevel(cwd: string): Promise<string | null> {
  try {
    const { stdout } = await runGit(cwd, ["rev-parse", "--show-toplevel"]);
    const top = stdout.trim();
    return top === "" ? null : top;
  } catch (e) {
    if (e instanceof GitError && e.code !== null) return null; // not a repo (128), bare repo…
    throw e;
  }
}

/** Throws `not_a_git_repo` unless `cwd` is inside a git work tree. */
export async function requireWorkTree(cwd: string): Promise<void> {
  if ((await gitTopLevel(cwd)) === null) {
    throw new ApiError("not_a_git_repo", `${cwd} is not inside a git work tree`);
  }
}

async function hasHead(cwd: string): Promise<boolean> {
  const { code } = await runGit(cwd, ["rev-parse", "--verify", "--quiet", "HEAD^{commit}"], {
    okCodes: [0, 1, 128],
  });
  return code === 0;
}

/** A full commit id, as git prints it. */
export const FULL_SHA = /^[0-9a-f]{40}$/;

/** Whether `sha` names a commit in the object database. */
export async function hasCommit(cwd: string, sha: string): Promise<boolean> {
  const { code } = await runGit(cwd, ["cat-file", "-e", `${sha}^{commit}`], {
    okCodes: [0, 1, 128],
  });
  return code === 0;
}

/** The checked-out branch, the short commit id on a detached HEAD, `null` before a first commit. */
async function currentBranch(top: string): Promise<string | null> {
  const symbolic = await runGit(top, ["symbolic-ref", "--short", "-q", "HEAD"], {
    okCodes: [0, 1, 128],
  });
  if (symbolic.code === 0) return symbolic.stdout.trim() || null;
  if (!(await hasHead(top))) return null;
  return (await runGit(top, ["rev-parse", "--short", "HEAD"])).stdout.trim() || null;
}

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

/**
 * The `origin` remote's URL as configured (not rewritten by `insteadOf`); `undefined` without
 * one. Fails with `git_failed`.
 */
export async function originUrl(cwd: string): Promise<string | undefined> {
  const args = ["config", "--get", "remote.origin.url"];
  try {
    const { code, stdout } = await runGit(cwd, args, { okCodes: [0, 1] });
    return (code === 0 && stdout.trim()) || undefined;
  } catch (e) {
    throw gitFailed(args, e);
  }
}

/** `{ branch, dirty, repo }`, or `null` outside a git work tree. */
export async function gitStatus(cwd: string): Promise<GitStatus | null> {
  const top = await gitTopLevel(cwd);
  if (top === null) return null;
  const [branch, status, origin] = await Promise.all([
    currentBranch(top),
    runGit(top, ["status", "--porcelain=v1", "-uno"]),
    originUrl(top),
  ]);
  const repo = origin === undefined ? undefined : parseGithubRemote(origin);
  return { branch, dirty: status.stdout.trim() !== "", ...(repo !== undefined && { repo }) };
}

interface ChangedFile {
  status: GitFileDiff["status"];
  path: string;
  oldPath?: string;
}

/** Parses `git diff --name-status -z` output. */
function parseNameStatus(out: string): ChangedFile[] {
  const parts = out.split("\0");
  const files: ChangedFile[] = [];
  let i = 0;
  while (i < parts.length) {
    const code = parts[i++];
    if (!code) continue;
    const letter = code[0];
    if (letter === "R" || letter === "C") {
      const oldPath = parts[i++] ?? "";
      const path = parts[i++] ?? "";
      files.push(letter === "R" ? { status: "renamed", path, oldPath } : { status: "added", path });
      continue;
    }
    const path = parts[i++] ?? "";
    const status = letter === "A" ? "added" : letter === "D" ? "deleted" : "modified";
    files.push({ status, path });
  }
  return files;
}

/** Splits a multi-file patch at its `diff --git` headers. */
function splitPatch(patch: string): string[] {
  if (patch === "") return [];
  const chunks: string[] = [];
  let start = 0;
  for (;;) {
    const next = patch.indexOf("\ndiff --git ", start);
    if (next < 0) break;
    chunks.push(patch.slice(start, next + 1));
    start = next + 1;
  }
  chunks.push(patch.slice(start));
  return chunks;
}

function isBinaryPatch(patch: string): boolean {
  return /^(Binary files .* differ|GIT binary patch)$/m.test(patch);
}

async function fileSize(path: string): Promise<number | undefined> {
  try {
    const s = await lstat(path);
    return s.isFile() ? s.size : undefined;
  } catch {
    return undefined;
  }
}

/** The `paths` (relative to `cwd`) whose working-tree file is over `MAX_PATCH_BYTES`. */
async function largeFiles(cwd: string, paths: string[]): Promise<string[]> {
  const sizes = await Promise.all(paths.map((path) => fileSize(join(cwd, path))));
  return paths.filter((_, i) => (sizes[i] ?? 0) > MAX_PATCH_BYTES);
}

/**
 * The `paths` (relative to `cwd`) whose blob at `rev` is over `MAX_PATCH_BYTES`, sized by a
 * single git process. Its input is line-based, so a path containing a newline goes unchecked;
 * `toDiff` still bounds its patch.
 */
async function largeBlobs(cwd: string, rev: string, paths: string[]): Promise<string[]> {
  const queried = paths.filter((path) => !path.includes("\n"));
  if (queried.length === 0) return [];
  const { stdout } = await runGit(cwd, ["cat-file", "--batch-check=%(objectsize)"], {
    input: queried.map((path) => `${rev}:./${path}\n`).join(""),
  });
  // One line per input line: the size, or `<object> missing`.
  const sizes = stdout.split("\n");
  return queried.filter((_, i) => Number(sizes[i]) > MAX_PATCH_BYTES);
}

function toDiff(file: ChangedFile, patch: string | undefined, tooLarge: boolean): GitFileDiff {
  const diff: GitFileDiff = { path: file.path, status: file.status, binary: false, tooLarge };
  if (file.oldPath !== undefined) diff.oldPath = file.oldPath;
  if (tooLarge || patch === undefined) return diff;
  if (isBinaryPatch(patch)) diff.binary = true;
  else if (Buffer.byteLength(patch) > MAX_PATCH_BYTES) diff.tooLarge = true;
  else diff.patch = patch;
  return diff;
}

const DIFF_FLAGS = ["--no-color", "--no-ext-diff", "--no-textconv", "-M", "--relative"] as const;

/**
 * The PR diff's flags (design/10-pr-review.md): the options that shape its hunks are pinned
 * rather than left to the user's git config (`diff.context`, `diff.algorithm`,
 * `diff.interHunkContext`, `diff.indentHeuristic`, and `diff.renameLimit`, past which an edited
 * rename becomes a deletion and an addition; 1000 is git's default).
 */
const PR_DIFF_FLAGS = [
  ...DIFF_FLAGS,
  "-U3",
  "--diff-algorithm=myers",
  "--inter-hunk-context=0",
  "--indent-heuristic",
  "-l1000",
] as const;

/**
 * Tracked changes under `cwd` from `from` to `to`, or to the working tree without `to`. Paths
 * are relative to `cwd`; changes outside its subtree are left out.
 */
async function trackedDiffs(
  cwd: string,
  from: string,
  to?: string,
  flags: readonly string[] = DIFF_FLAGS,
): Promise<GitFileDiff[]> {
  const revs = to === undefined ? [from] : [from, to];
  const listed = parseNameStatus(
    (await runGit(cwd, ["diff", ...flags, "--name-status", "-z", ...revs])).stdout,
  );
  if (listed.length === 0) return [];

  const deleted = listed.filter((f) => f.status === "deleted").map((f) => f.path);
  const present = listed.filter((f) => f.status !== "deleted").map((f) => f.path);
  const large = new Set(
    (
      await Promise.all([
        largeBlobs(cwd, from, deleted),
        to === undefined ? largeFiles(cwd, present) : largeBlobs(cwd, to, present),
      ])
    ).flat(),
  );
  const exclude = [...large].map((path) => `:(exclude,literal)${path}`);
  const patchArgs = ["diff", ...flags, "--patch", ...revs, "--", ".", ...exclude];
  const chunks = splitPatch((await runGit(cwd, patchArgs)).stdout);
  const withPatch = listed.filter((f) => !large.has(f.path));

  // Both listings come from the same diff machinery, so their order matches. A count mismatch
  // (e.g. a type change, which the patch shows as delete + add) falls back to per-file diffs.
  if (chunks.length === withPatch.length) {
    let i = 0;
    return listed.map((file) =>
      large.has(file.path) ? toDiff(file, undefined, true) : toDiff(file, chunks[i++], false),
    );
  }
  return mapLimit(listed, FILE_DIFF_CONCURRENCY, async (file) => {
    if (large.has(file.path)) return toDiff(file, undefined, true);
    const paths = file.oldPath === undefined ? [file.path] : [file.oldPath, file.path];
    const { stdout } = await runGit(cwd, [
      "--literal-pathspecs",
      "diff",
      ...flags,
      "--patch",
      ...revs,
      "--",
      ...paths,
    ]);
    return toDiff(file, stdout, false);
  });
}

async function untrackedDiff(cwd: string, path: string): Promise<GitFileDiff> {
  const file: ChangedFile = { status: "untracked", path };
  if (path.endsWith("/")) {
    // A nested repository: listed, never diffed.
    return toDiff({ ...file, path: path.slice(0, -1) }, undefined, false);
  }
  const size = await fileSize(join(cwd, path));
  if (size !== undefined && size > MAX_PATCH_BYTES) return toDiff(file, undefined, true);
  // Exit code 1 means "differences found", the normal outcome here.
  const { stdout } = await runGit(
    cwd,
    ["diff", "--no-index", "--no-color", "--no-ext-diff", "--", "/dev/null", path],
    { okCodes: [0, 1] },
  );
  return toDiff(file, stdout, false);
}

async function mapLimit<T, R>(items: T[], limit: number, fn: (item: T) => Promise<R>) {
  const results = new Array<R>(items.length);
  let next = 0;
  const worker = async () => {
    while (next < items.length) {
      const i = next++;
      results[i] = await fn(items[i] as T);
    }
  };
  await Promise.all(Array.from({ length: Math.min(limit, items.length) }, worker));
  return results;
}

/** Untracked, non-ignored files under `cwd` as new-file patches, paths relative to `cwd`. */
async function untrackedDiffs(cwd: string): Promise<GitFileDiff[]> {
  const { stdout } = await runGit(cwd, ["ls-files", "--others", "--exclude-standard", "-z"]);
  const paths = stdout.split("\0").filter((p) => p !== "");
  return mapLimit(paths, FILE_DIFF_CONCURRENCY, (p) => untrackedDiff(cwd, p));
}

async function shortRev(cwd: string, rev: string): Promise<string> {
  // Plain `--short` follows core.abbrev, which may be as low as 4.
  return (await runGit(cwd, ["rev-parse", "--short=7", rev])).stdout.trim();
}

async function refExists(cwd: string, ref: string): Promise<boolean> {
  const { code } = await runGit(cwd, ["show-ref", "--verify", "--quiet", ref], { okCodes: [0, 1] });
  return code === 0;
}

/**
 * The merge-base of branch `base` and `HEAD`, taking `base` from `origin/<base>` when it exists
 * (a local branch may lag behind it), else from the local branch. Throws `invalid_body` when
 * neither exists or there is no merge-base.
 */
async function mergeBase(cwd: string, base: string): Promise<string> {
  // `show-ref --verify` takes only a full ref name, so expressions like `main~1` are rejected;
  // `HEAD` would match the symbolic `origin/HEAD`.
  let ref: string | undefined;
  if (!base.startsWith("-") && base !== "HEAD") {
    for (const candidate of [`refs/remotes/origin/${base}`, `refs/heads/${base}`]) {
      if (await refExists(cwd, candidate)) {
        ref = candidate;
        break;
      }
    }
  }
  if (ref === undefined) throw new ApiError("invalid_body", `unknown branch ${base}`);
  const { code, stdout } = await runGit(cwd, ["merge-base", ref, "HEAD"], { okCodes: [0, 1] });
  if (code === 1) throw new ApiError("invalid_body", `${base} and HEAD have no common commit`);
  return stdout.trim();
}

/** Paths under `cwd` whose working-tree copy differs from `HEAD`. */
async function worktreeChangedPaths(cwd: string): Promise<Set<string>> {
  const { stdout } = await runGit(cwd, [
    "diff",
    "--name-only",
    "-z",
    "--no-renames",
    "--relative",
    "HEAD",
  ]);
  return new Set(stdout.split("\0").filter((p) => p !== ""));
}

/** The changes under `cwd` from commit `from` to commit `to`, both named in the response. */
async function rangeDiff(cwd: string, from: string, to: string): Promise<GitDiffResponse> {
  for (const sha of [from, to]) {
    if (!(await hasCommit(cwd, sha))) {
      throw new ApiError("git_failed", `commit ${sha} is missing from the repository`);
    }
  }
  const [files, oldRev, newRev] = await Promise.all([
    trackedDiffs(cwd, from, to, PR_DIFF_FLAGS),
    shortRev(cwd, from),
    shortRev(cwd, to),
  ]);
  return { files, oldRev, newRev };
}

export interface GitDiffOptions {
  /**
   * Branch to diff against, from its merge-base with `HEAD` (branch mode): `origin/<base>` when
   * it exists, else the local branch.
   */
  base?: string;
  /** Branch mode: diff the merge-base against the working tree, untracked files included. */
  uncommitted?: boolean;
  /**
   * PR mode: from one commit to another, both read from the object database, with the hunk
   * options pinned (`PR_DIFF_FLAGS`); `base` is ignored.
   */
  range?: { from: string; to: string };
}

/**
 * The changes under `cwd` (design/07-code-review.md, "Diff modes"), paths relative to `cwd`.
 * Without `base`: tracked files against `HEAD` (the empty tree without commits), plus untracked
 * files as new-file patches. With `base` (`origin/<base>` when it exists, else the local
 * branch): from its merge-base with `HEAD` to the working tree
 * plus untracked files (`uncommitted`), or to `HEAD`. With `range`: between two commits, which
 * needn't be checked out (a PR). Throws `not_a_git_repo` outside a work tree, `invalid_body` for
 * an unusable `base` and `git_failed` for a `range` commit that is missing.
 */
export async function gitDiff(cwd: string, opts: GitDiffOptions = {}): Promise<GitDiffResponse> {
  await requireWorkTree(cwd);
  if (opts.range !== undefined) return rangeDiff(cwd, opts.range.from, opts.range.to);
  const committed = await hasHead(cwd);
  if (opts.base === undefined) {
    const [tracked, untracked, oldRev] = await Promise.all([
      trackedDiffs(cwd, committed ? "HEAD" : EMPTY_TREE),
      untrackedDiffs(cwd),
      committed ? shortRev(cwd, "HEAD") : undefined,
    ]);
    const files = [...tracked, ...untracked];
    return oldRev === undefined ? { files } : { files, oldRev };
  }

  if (!committed) throw new ApiError("invalid_body", "no commits yet");
  const base = await mergeBase(cwd, opts.base);
  const oldRev = await shortRev(cwd, base);
  if (opts.uncommitted) {
    const [tracked, untracked] = await Promise.all([trackedDiffs(cwd, base), untrackedDiffs(cwd)]);
    return { files: [...tracked, ...untracked], oldRev };
  }
  const [files, changed, newRev] = await Promise.all([
    trackedDiffs(cwd, base, "HEAD"),
    worktreeChangedPaths(cwd),
    shortRev(cwd, "HEAD"),
  ]);
  for (const file of files) if (changed.has(file.path)) file.worktreeChanged = true;
  return { files, oldRev, newRev };
}
