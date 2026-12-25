/**
 * Pushes a commit to a pull request of a `review` conversation (`dev/harness.ts`), which makes it Outdated
 * at the next poll, and prints its id. The commit adds `pushed-<n>.txt`.
 *
 *   node dev/push-to-pr.ts <the conversation's folder> <number of the pull request>
 */
import { git } from "./review-repo.ts";

const [folder, number] = process.argv.slice(2);
if (folder === undefined || number === undefined) {
  throw new Error("usage: node dev/push-to-pr.ts <folder> <number>");
}
// Made in the origin itself, so the folder doesn't have it before it is fetched.
const origin = git(folder, ["ls-remote", "--get-url", "origin"]).trim();
const ref = `refs/pull/${number}/head`;
const head = git(origin, ["rev-parse", "--verify", ref]).trim();
const count = git(origin, ["rev-list", "--count", head]).trim();
const blob = git(origin, ["hash-object", "-w", "--stdin"], `The commit after ${count} others.\n`);
const files = git(origin, ["ls-tree", head]);
const tree = git(origin, ["mktree"], `${files}100644 blob ${blob.trim()}\tpushed-${count}.txt\n`);
const pushed = git(origin, ["commit-tree", tree.trim(), "-p", head, "-m", "Push more"]).trim();
git(origin, ["update-ref", ref, pushed]);
console.log(pushed);
