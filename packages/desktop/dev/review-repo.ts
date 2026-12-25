/**
 * The repository of a `review` conversation (`dev/harness.ts`): something for every state of the review
 * pane. Its `origin` is on GitHub as `octo/repo` by its URL, which `insteadOf` turns into a bare
 * repository beside it. Commits have fixed dates, so their ids are the same every time.
 *
 * - The folder is on `feature/tokens`, two commits past the first one of `main`: `src/tokens.ts` added,
 *   `src/parser.ts` changed, `src/legacy.ts` deleted. `main` has gone on since.
 * - Not committed: `src/parser.ts` changed at both ends, `docs/release notes.md`, `data/words.ts` (3200
 *   lines) in three places, `assets/logo.png`, `src/notes.ts` added, `src/old.ts` deleted,
 *   `src/old-name.ts` renamed and changed, and new files: `scratch/todo.txt`, `scratch/large.log` (over
 *   the 1 MB that the server shows).
 * - `origin` has a branch `next` that only a fetch brings.
 * - Pull requests: #7 open, #8 merged, #9 closed. Any other number isn't one. `dev/gh.ts` answers for
 *   GitHub from the file `prs`; `dev/push-to-pr.ts` pushes to one.
 */
import { execFileSync } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { gitEnv } from "../../../e2e/harness/git.ts";

const ORIGIN_URL = "git@github.com:octo/repo.git";
const IDENTITY = ["-c", "user.email=dev@example.com", "-c", "user.name=dev"];

/** What GitHub knows of a pull request besides its commits. */
export interface Pr {
  number: number;
  title: string;
  state: "OPEN" | "CLOSED" | "MERGED";
  body: string;
  headRefName: string;
  baseRefOid: string;
}

/** Runs git without the developer's settings; returns what it prints. */
export function git(dir: string, args: string[], input?: string, date?: string): string {
  const dates = date && { GIT_AUTHOR_DATE: date, GIT_COMMITTER_DATE: date };
  const env = { ...gitEnv(process.env), ...dates };
  return execFileSync("git", [...IDENTITY, ...args], { cwd: dir, env, input, encoding: "utf8" });
}

/** A text of `count` lines, those in `changed` with something else in them. */
function text(count: number, line: (n: number) => string, changed: number[] = []): string {
  const lines = Array.from({ length: count }, (_, i) =>
    changed.includes(i + 1) ? `${line(i + 1)} // changed` : line(i + 1),
  );
  return `${lines.join("\n")}\n`;
}

const constant = (name: string) => (n: number) => `export const ${name}${n} = ${n};`;
const parser = (...changed: number[]) =>
  text(200, (n) => `  if (at === ${n}) return ${n};`, changed);
const words = (...changed: number[]) => text(3200, (n) => `  "word ${n} of the list",`, changed);
const notes = (last: string) => `# Release notes\n\n- The first release.\n- ${last}\n`;
const PNG = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==",
  "base64",
);

const FIRST: Record<string, string | Buffer> = {
  "README.md": "# Example\n\nA project to review.\n",
  "assets/logo.png": PNG,
  "data/words.ts": words(),
  "docs/release notes.md": notes("Nothing else."),
  "src/app.ts": text(12, constant("line")),
  "src/legacy.ts": text(20, constant("legacy")),
  "src/lib/util.ts": text(60, constant("util")),
  "src/old-name.ts": text(30, constant("name")),
  "src/old.ts": text(8, constant("old")),
  "src/parser.ts": parser(),
};

function write(dir: string, files: Record<string, string | Buffer>): void {
  for (const [path, content] of Object.entries(files)) {
    mkdirSync(dirname(join(dir, path)), { recursive: true });
    writeFileSync(join(dir, path), content);
  }
}

/**
 * Makes the repository in `folder`, which it replaces, with its origin in `originDir`, and writes what
 * GitHub knows of its pull requests to `prs`.
 */
export function makeReviewRepo(folder: string, originDir: string, prs: string): void {
  const origin = join(originDir, `${basename(folder)}.git`);
  const seed = `${origin}.seed`;
  mkdirSync(seed, { recursive: true });
  let minute = 0;
  const date = () => `2026-01-05T10:${String(minute++).padStart(2, "0")}:00Z`;
  const commit = (dir: string, message: string, files: Record<string, string | Buffer> = {}) => {
    write(dir, files);
    git(dir, ["add", "-A"]);
    git(dir, ["commit", "-q", "-m", message], undefined, date());
    return git(dir, ["rev-parse", "HEAD"]).trim();
  };
  const branch = (name: string, from: string) =>
    git(seed, ["checkout", "-q", "--no-track", "-b", name, from]);

  git(originDir, ["init", "-q", "--bare", "-b", "main", origin]);
  git(seed, ["init", "-q", "-b", "main"]);
  const first = commit(seed, "The first commit", FIRST);

  branch("speed-up-parser", first);
  commit(seed, "Cache what was parsed", {
    "src/cache.ts": text(40, constant("cached")),
    "src/parser.ts": parser(20),
  });
  const open = commit(seed, "Tell of it", {
    "docs/release notes.md": notes("The parser is faster."),
    "src/parser.ts": parser(20, 180),
  });
  branch("license", first);
  const merged = commit(seed, "Add a license", { LICENSE: "Do as you like.\n" });
  branch("regex", first);
  const closed = commit(seed, "Parse with a regular expression", { "src/parser.ts": parser(100) });

  git(seed, ["checkout", "-q", "main"]);
  git(seed, ["merge", "-q", "--no-ff", "-m", "Merge #8", merged], undefined, date());
  commit(seed, "Say more", { "README.md": "# Example\n\nA project to review, with a license.\n" });
  const pulls = [
    `${open}:refs/pull/7/head`,
    `${merged}:refs/pull/8/head`,
    `${closed}:refs/pull/9/head`,
  ];
  git(seed, ["push", "-q", origin, "main", `${first}:refs/heads/release/1.0`, ...pulls]);

  // Not as a local clone, which would bring the commits of the pull requests along.
  rmSync(folder, { recursive: true, force: true });
  git(originDir, ["clone", "-q", "--no-local", origin, folder]);
  git(folder, ["config", "remote.origin.url", ORIGIN_URL]);
  git(folder, ["config", `url.${origin}.insteadOf`, ORIGIN_URL]);
  git(seed, ["push", "-q", origin, "main:refs/heads/next"]);
  rmSync(seed, { recursive: true, force: true });

  git(folder, ["checkout", "-q", "--no-track", "-b", "feature/tokens", first]);
  commit(folder, "Read tokens", {
    "src/parser.ts": parser(100),
    "src/tokens.ts": text(25, constant("token")),
  });
  rmSync(join(folder, "src/legacy.ts"));
  commit(folder, "Drop the legacy parser");

  git(folder, ["mv", "src/old-name.ts", "src/new-name.ts"]);
  write(folder, { "src/notes.ts": text(5, constant("note")) });
  git(folder, ["add", "src/notes.ts"]);
  rmSync(join(folder, "src/old.ts"));
  write(folder, {
    "assets/logo.png": Buffer.concat([PNG, Buffer.from("\0")]),
    "data/words.ts": words(10, 1600, 3190),
    "docs/release notes.md": notes("Tokens."),
    "scratch/large.log": text(40_000, (n) => `line ${n} of a log that is too large`),
    "scratch/todo.txt": "Look at the parser again.\n",
    "src/new-name.ts": text(30, constant("name"), [15]),
    "src/parser.ts": parser(5, 100, 190),
  });

  const known: Pr[] = [
    {
      number: 7,
      title: "Speed up the parser",
      state: "OPEN",
      body: "Parsing the same text **twice** costs nothing now.\n\n- `src/cache.ts` keeps what was parsed\n- See #8\n",
      headRefName: "speed-up-parser",
      baseRefOid: first,
    },
    {
      number: 8,
      title: "Add a license",
      state: "MERGED",
      body: "So that others can use it.",
      headRefName: "license",
      baseRefOid: first,
    },
    {
      number: 9,
      title: "Parse with a regular expression",
      state: "CLOSED",
      body: "",
      headRefName: "regex",
      baseRefOid: first,
    },
  ];
  mkdirSync(dirname(prs), { recursive: true });
  writeFileSync(prs, JSON.stringify(known, null, 2));
}
