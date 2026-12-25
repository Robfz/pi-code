/**
 * The `gh` that the harness's server runs: `gh pr view <number> --repo octo/repo --json <fields>` in the
 * folder of a `review` conversation, as the real one answers.
 *
 *   node dev/gh.ts <folder with a <name of the conversation's folder>.json> <arguments of gh>
 */
import { existsSync, readFileSync } from "node:fs";
import { basename, join } from "node:path";
import { git, type Pr } from "./review-repo.ts";

function fail(message: string): never {
  console.error(message);
  process.exit(1);
}

const [folder = "", ...args] = process.argv.slice(2);
const [command, subcommand, number, repoFlag, repo, jsonFlag, fields = ""] = args;
if (
  `${command} ${subcommand} ${repoFlag} ${repo} ${jsonFlag}` !== "pr view --repo octo/repo --json"
) {
  fail(`unexpected: gh ${args.join(" ")}`);
}
const file = join(folder, `${basename(process.cwd())}.json`);
const prs: Pr[] = existsSync(file) ? JSON.parse(readFileSync(file, "utf8")) : [];
const pr = prs.find((pr) => String(pr.number) === number);
if (pr === undefined) {
  fail(
    `GraphQL: Could not resolve to a PullRequest with the number of ${number}. (repository.pullRequest)`,
  );
}
const [headRefOid] = git(process.cwd(), ["ls-remote", "origin", `refs/pull/${number}/head`]).split(
  "\t",
);
const known: Record<string, unknown> = {
  ...pr,
  url: `https://github.com/${repo}/pull/${number}`,
  baseRefName: "main",
  headRefOid,
};
console.log(
  JSON.stringify(Object.fromEntries(fields.split(",").map((name) => [name, known[name]]))),
);
