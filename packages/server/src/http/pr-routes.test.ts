import { mkdirSync, rmSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type {
  AgentInfo,
  FileContentResponse,
  GitDiffResponse,
  PrAttachment,
  Snapshot,
} from "@pi-code/protocol";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { SpawnRequest } from "../agents/agent-manager.ts";
import type { ErrorEnvelope } from "../errors.ts";
import { remotePrHeads } from "../git/pr.ts";
import { type Harness, promptAndSettle, startHarness } from "../testing/http-harness.ts";
import { git } from "../testing/layout-repo.ts";
import { type FakePr, fakeGh, makePrRepo, type PrRepo, pushToPr } from "../testing/pr-repo.ts";
import { prNumberParam } from "./pr-routes.ts";

// The real `remotePrHeads`, watched, to count `git ls-remote` calls and tell a failed poll from
// one that never ran.
vi.mock("../git/pr.ts", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../git/pr.ts")>();
  return { ...actual, remotePrHeads: vi.fn(actual.remotePrHeads) };
});

const MINI_PI = fileURLToPath(new URL("../testing/mini-pi.ts", import.meta.url));

let harness: Harness | undefined;

afterEach(async () => {
  vi.restoreAllMocks();
  await harness?.close();
  harness = undefined;
});

/** A harness running mini-pi in a clone of a repo with PRs 7 (open) and 8 (merged). */
async function start(prs: (repo: PrRepo) => FakePr[]) {
  let h: Harness | undefined;
  const sessions = () => join((h as Harness).agentDir, "sessions", "--project--");
  const command = (req: SpawnRequest) => ({
    bin: process.execPath,
    args: [MINI_PI, ...(req.sessionFile ? ["--session", req.sessionFile] : [])],
    env: { ...process.env, MINI_PI_SESSION_DIR: sessions() },
  });
  // Answers for the PRs as they are once the repo exists; `setPrs` changes them.
  let fake = fakeGh([]);
  h = await startHarness({ command, gh: (cwd, args) => fake(cwd, args) });
  harness = h;
  mkdirSync(sessions(), { recursive: true });
  const repo = makePrRepo(h.root, h.project);
  fake = fakeGh(prs(repo));
  return {
    h,
    repo,
    /** The `gh` calls made since the PRs were last set. */
    ghCalls: () => fake.calls,
    setPrs: (next: FakePr[]) => {
      fake = fakeGh(next);
    },
  };
}

const OPEN = (repo: PrRepo): FakePr => ({
  number: 7,
  state: "OPEN",
  baseRefOid: repo.root,
  headRefOid: repo.head,
});

const MERGED = (repo: PrRepo): FakePr => ({
  number: 8,
  state: "MERGED",
  baseRefOid: repo.mergedBase,
  headRefOid: repo.mergedHead,
});

function openPr(h: Harness, agentId: string, number: number) {
  return h.json<{ pr: PrAttachment } & Partial<ErrorEnvelope>>(
    "POST",
    `/api/agents/${agentId}/prs`,
    { number },
  );
}

function refreshPr(h: Harness, agentId: string, number: number) {
  return h.json<{ pr: PrAttachment } & Partial<ErrorEnvelope>>(
    "POST",
    `/api/agents/${agentId}/prs/${number}/refresh`,
    {},
  );
}

/** Sends a prompt and waits for its reply. */
async function send(h: Harness, agentId: string, message: string) {
  await promptAndSettle(h, agentId, message);
}

/** The text of the agent's user messages, in order. */
async function userMessages(h: Harness, agentId: string): Promise<string[]> {
  const snapshot: Snapshot = await h.snapshot(agentId);
  return snapshot.transcript.entries.flatMap((entry) => {
    if (entry.type !== "message" || entry.message.role !== "user") return [];
    const content = entry.message.content;
    return [
      typeof content === "string"
        ? content
        : content.map((c) => ("text" in c ? c.text : "")).join(""),
    ];
  });
}

const fileOf = (h: Harness, agentId: string) => h.manager.require(agentId).sessionFile as string;

const prRefs = (dir: string) =>
  git(dir, "for-each-ref", "--format=%(refname)", "refs/pi-code/")
    .split("\n")
    .filter(Boolean)
    .sort();

describe("POST /api/agents/:id/prs", () => {
  it("opens the PR view-only: fetched, pinned and stored, the agent told nothing", async () => {
    const { h, repo } = await start((r) => [OPEN(r), MERGED(r)]);
    const agent = await h.open();
    const res = await openPr(h, agent.id, 7);
    expect(res.status).toBe(200);
    expect(res.body.pr).toEqual({
      repo: "octo/repo",
      number: 7,
      title: "PR 7",
      body: "The description.",
      url: "https://github.com/octo/repo/pull/7",
      state: "open",
      baseRefName: "main",
      headRefName: "pr-7",
      baseSha: repo.root,
      headSha: repo.head,
      remoteHeadSha: repo.head,
    });
    const file = fileOf(h, agent.id);
    expect(h.prService.store.get(file, 7)?.headSha).toBe(repo.head);
    expect(await userMessages(h, agent.id)).toEqual([]);
    expect(prRefs(h.project)).toEqual(
      [`refs/pi-code/pr/7/${repo.head}`, `refs/pi-code/pr/7/${repo.root}`].sort(),
    );
    // The working tree is untouched.
    expect(git(h.project, "rev-parse", "--abbrev-ref", "HEAD").trim()).toBe("main");

    // A second PR joins the list after the first.
    expect((await openPr(h, agent.id, 8)).status).toBe(200);
    expect(h.prService.store.list(file).map((pr) => pr.number)).toEqual([7, 8]);
  });

  it("is idempotent for a PR already open", async () => {
    const { h, ghCalls } = await start((r) => [OPEN(r)]);
    const agent = await h.open();
    const [first, second] = await Promise.all([openPr(h, agent.id, 7), openPr(h, agent.id, 7)]);
    expect(first.status).toBe(200);
    expect(second.body).toEqual(first.body);
    const third = await openPr(h, agent.id, 7);
    expect(third.body).toEqual(first.body);
    expect(ghCalls()).toHaveLength(1);
    expect(h.prService.store.list(fileOf(h, agent.id))).toHaveLength(1);
  });

  it("answers 404 pr_not_found for a number that isn't a PR", async () => {
    const { h } = await start((r) => [OPEN(r)]);
    const agent = await h.open();
    const res = await openPr(h, agent.id, 99);
    expect(res.status).toBe(404);
    expect(res.body.error?.code).toBe("pr_not_found");
    expect(h.prService.store.current()).toEqual({});
  });

  it("refuses a malformed body, a non-GitHub origin and a folder outside git", async () => {
    const { h } = await start((r) => [OPEN(r)]);
    const agent = await h.open();
    for (const body of [{ number: "7" }, { number: 0 }, { number: 1.5 }, { number: 7, x: 1 }]) {
      const res = await h.json<ErrorEnvelope>("POST", `/api/agents/${agent.id}/prs`, body);
      expect(res.status).toBe(400);
      expect(res.body.error.code).toBe("invalid_body");
    }
    git(h.project, "config", "remote.origin.url", "https://example.com/octo/repo.git");
    expect((await openPr(h, agent.id, 7)).body.error?.code).toBe("not_a_github_repo");
    rmSync(join(h.project, ".git"), { recursive: true, force: true });
    const res = await openPr(h, agent.id, 7);
    expect(res.status).toBe(404);
    expect(res.body.error?.code).toBe("not_a_git_repo");
    expect(h.prService.store.current()).toEqual({});
  });

  it("serves each PR's diff and the files at its commits", async () => {
    const { h, repo } = await start((r) => [OPEN(r), MERGED(r)]);
    const agent = await h.open();
    await openPr(h, agent.id, 7);
    await openPr(h, agent.id, 8);

    const diff = await h.json<GitDiffResponse>("GET", `/api/agents/${agent.id}/git/diff?pr=7`);
    expect(diff.status).toBe(200);
    expect(diff.body.files.map((f) => [f.status, f.path])).toEqual([
      ["modified", "a.txt"],
      ["added", "b.txt"],
    ]);
    expect(diff.body.oldRev).toBe(repo.root.slice(0, 7));
    expect(diff.body.newRev).toBe(repo.head.slice(0, 7));

    // A merged PR is pinned on GitHub's recorded base.
    const merged = await h.json<GitDiffResponse>("GET", `/api/agents/${agent.id}/git/diff?pr=8`);
    expect(merged.body.files.map((f) => f.path)).toEqual(["d.txt"]);
    expect(h.prService.store.get(fileOf(h, agent.id), 8)?.baseSha).toBe(repo.mergedBase);

    // b.txt exists only at the PR head, not on disk.
    const rev = repo.head.slice(0, 7);
    const file = await h.json<FileContentResponse>(
      "GET",
      `/api/agents/${agent.id}/files/content?path=b.txt&rev=${rev}`,
    );
    expect(file.body).toEqual({
      path: "b.txt",
      rev,
      content: "b\n",
      binary: false,
      tooLarge: false,
    });

    const missing = await h.json<ErrorEnvelope>("GET", `/api/agents/${agent.id}/git/diff?pr=9`);
    expect(missing.status).toBe(404);
    expect(missing.body.error.code).toBe("pr_not_found");
    const bad = await h.json<ErrorEnvelope>("GET", `/api/agents/${agent.id}/git/diff?pr=x`);
    expect(bad.status).toBe(400);
  });

  it("pins a worktree conversation's commits in the repository's shared refs", async () => {
    const { h, repo } = await start((r) => [OPEN(r)]);
    const worktree = join(h.home, "wt");
    git(h.project, "worktree", "add", "-q", worktree);
    const opened = await h.json<{ agent: AgentInfo }>("POST", "/api/agents", { cwd: worktree });
    expect(opened.status).toBe(201);
    const inWorktree = opened.body.agent.id;
    await h.waitForStatus(inWorktree, "ready");
    expect((await openPr(h, inWorktree, 7)).status).toBe(200);
    const commonDir = git(h.project, "rev-parse", "--path-format=absolute", "--git-common-dir");
    expect(h.prService.store.get(fileOf(h, inWorktree), 7)?.gitDir).toBe(commonDir.trim());

    // The main checkout's conversation moves on, dropping its own pin of the first head.
    const main = await h.open();
    await openPr(h, main.id, 7);
    const pushed = pushToPr(repo, h.root);
    expect((await refreshPr(h, main.id, 7)).status).toBe(200);
    // The worktree conversation still pins it.
    expect(prRefs(worktree)).toEqual(
      [
        `refs/pi-code/pr/7/${pushed}`,
        `refs/pi-code/pr/7/${repo.head}`,
        `refs/pi-code/pr/7/${repo.root}`,
      ].sort(),
    );
  });
});

describe("prNumberParam", () => {
  it.each(["7", "12", "9007199254740991"])("reads %s", (raw) => {
    expect(prNumberParam(raw)).toBe(Number(raw));
  });

  it.each(["x", "", "0", "07", "-1", "+7", "7.0", "1e3", " 7", "9007199254740992"])(
    "refuses %j",
    (raw) => {
      expect(() => prNumberParam(raw)).toThrow(expect.objectContaining({ code: "invalid_body" }));
    },
  );
});

describe("DELETE /api/agents/:id/prs/:number", () => {
  it("closes the PR, unpins what nothing else pins and tells the agent nothing", async () => {
    const { h, repo } = await start((r) => [OPEN(r), MERGED(r)]);
    const agent = await h.open();
    await openPr(h, agent.id, 7);
    await openPr(h, agent.id, 8);
    const file = fileOf(h, agent.id);
    const client = h.stream();
    expect((await h.api("DELETE", `/api/agents/${agent.id}/prs/7`)).status).toBe(204);
    await client.waitFor(
      (f) => f.type === "prs" && f.prs[file]?.map((pr) => pr.number).join() === "8",
    );
    expect(prRefs(h.project)).toEqual(
      [`refs/pi-code/pr/8/${repo.mergedBase}`, `refs/pi-code/pr/8/${repo.mergedHead}`].sort(),
    );
    // Closing a PR that isn't open is a no-op.
    expect((await h.api("DELETE", `/api/agents/${agent.id}/prs/7`)).status).toBe(204);
    expect((await h.api("DELETE", `/api/agents/${agent.id}/prs/8`)).status).toBe(204);
    expect(h.prService.store.current()).toEqual({});
    expect(prRefs(h.project)).toEqual([]);
    expect(await userMessages(h, agent.id)).toEqual([]);
    expect((await h.api("DELETE", `/api/agents/${agent.id}/prs/x`)).status).toBe(400);
  });
});

describe("POST /api/agents/:id/prs/:number/refresh", () => {
  it("re-fetches and re-pins the PR, and tells the agent nothing", async () => {
    const { h, repo, setPrs } = await start((r) => [OPEN(r)]);
    const agent = await h.open();
    await openPr(h, agent.id, 7);
    await send(h, agent.id, "Look at #7");
    const file = fileOf(h, agent.id);
    const before = await userMessages(h, agent.id);

    const pushed = pushToPr(repo, h.root);
    setPrs([{ ...OPEN(repo), title: "Renamed", body: "New text", state: "CLOSED" }]);
    const res = await refreshPr(h, agent.id, 7);
    expect(res.status).toBe(200);
    expect(res.body.pr).toMatchObject({
      title: "Renamed",
      body: "New text",
      state: "closed",
      headSha: pushed,
      remoteHeadSha: pushed,
    });
    expect(h.prService.store.get(file, 7)?.headSha).toBe(pushed);
    expect(await userMessages(h, agent.id)).toEqual(before);
    // Only the pins the store holds stay.
    expect(prRefs(h.project)).toEqual(
      [`refs/pi-code/pr/7/${pushed}`, `refs/pi-code/pr/7/${repo.root}`].sort(),
    );
  });

  it("re-pins a PR merged since on GitHub's recorded base", async () => {
    const { h, repo, setPrs } = await start((r) => [OPEN(r)]);
    const agent = await h.open();
    await openPr(h, agent.id, 7);
    // main fast-forwards to the PR's head: its merge-base with main is the head itself now.
    git(repo.origin, "update-ref", "refs/heads/main", repo.head);
    setPrs([{ ...OPEN(repo), state: "MERGED" }]);
    const res = await refreshPr(h, agent.id, 7);
    expect(res.body.pr).toMatchObject({ state: "merged", baseSha: repo.root, headSha: repo.head });
  });

  it("answers 404 for a PR that isn't open in the conversation", async () => {
    const { h } = await start((r) => [OPEN(r)]);
    const agent = await h.open();
    const res = await refreshPr(h, agent.id, 7);
    expect(res.status).toBe(404);
    expect(res.body.error?.code).toBe("pr_not_found");
  });

  it("answers 400 for a number that isn't a PR number", async () => {
    const { h } = await start((r) => [OPEN(r)]);
    const agent = await h.open();
    await openPr(h, agent.id, 7);
    const res = await h.json<ErrorEnvelope>("POST", `/api/agents/${agent.id}/prs/07/refresh`, {});
    expect(res.status).toBe(400);
    expect(res.body.error.code).toBe("invalid_body");
  });
});

describe("POST /api/agents/:id/prs/poll", () => {
  /** PR 9, open, its head on origin at `head`. */
  const NINE = (repo: PrRepo): FakePr => ({
    number: 9,
    state: "OPEN",
    baseRefOid: repo.root,
    headRefOid: repo.mergedHead,
  });

  it("reads every unmerged PR's head in one ls-remote, after turns too", async () => {
    const { h, repo } = await start((r) => [OPEN(r), MERGED(r), NINE(r)]);
    git(repo.origin, "update-ref", "refs/pull/9/head", repo.mergedHead);
    const agent = await h.open();
    for (const number of [7, 8, 9]) await openPr(h, agent.id, number);
    const file = fileOf(h, agent.id);
    const client = h.stream();
    const remoteHeads = vi.mocked(remotePrHeads);
    remoteHeads.mockClear();

    const pushed = pushToPr(repo, h.root);
    git(repo.origin, "update-ref", "refs/pull/8/head", repo.root);
    expect((await h.api("POST", `/api/agents/${agent.id}/prs/poll`, {})).status).toBe(204);
    expect(remoteHeads).toHaveBeenCalledTimes(1);
    expect(remoteHeads.mock.calls[0]?.[1]).toEqual([7, 9]);
    const stored = h.prService.store.list(file);
    expect(stored.map((pr) => [pr.number, pr.headSha, pr.remoteHeadSha])).toEqual([
      [7, repo.head, pushed],
      [8, repo.mergedHead, repo.mergedHead],
      [9, repo.mergedHead, repo.mergedHead],
    ]);
    await client.waitFor((f) => f.type === "prs" && f.prs[file]?.[0]?.remoteHeadSha === pushed);

    // A turn's end polls too, once the last poll is old enough.
    const second = pushToPr(repo, h.root, "f.txt");
    const now = Date.now;
    vi.spyOn(Date, "now").mockImplementation(() => now() + 60_000);
    await promptAndSettle(h, agent.id);
    await client.waitFor((f) => f.type === "prs" && f.prs[file]?.[0]?.remoteHeadSha === second);
  });

  it("skips a conversation without unmerged PRs", async () => {
    const { h, repo } = await start((r) => [MERGED(r)]);
    const agent = await h.open();
    const remoteHeads = vi.mocked(remotePrHeads);
    remoteHeads.mockClear();
    expect((await h.api("POST", `/api/agents/${agent.id}/prs/poll`, {})).status).toBe(204);
    await openPr(h, agent.id, 8);
    git(repo.origin, "update-ref", "refs/pull/8/head", repo.root);
    expect((await h.api("POST", `/api/agents/${agent.id}/prs/poll`, {})).status).toBe(204);
    expect(remoteHeads).not.toHaveBeenCalled();
    expect(h.prService.store.get(fileOf(h, agent.id), 8)?.remoteHeadSha).toBe(repo.mergedHead);
  });

  it("shares a running poll and keeps the last state when it fails", async () => {
    const { h, repo } = await start((r) => [OPEN(r)]);
    const opened = await h.open();
    await openPr(h, opened.id, 7);
    const agent = h.manager.require(opened.id);
    const file = agent.sessionFile as string;
    const first = h.prService.poll(agent);
    expect(h.prService.poll(agent)).toBe(first);
    await first;

    pushToPr(repo, h.root);
    git(h.project, "config", "remote.origin.url", join(h.root, "missing.git"));
    const remoteHeads = vi.mocked(remotePrHeads);
    remoteHeads.mockClear();
    expect((await h.api("POST", `/api/agents/${opened.id}/prs/poll`, {})).status).toBe(204);
    // The poll ran and failed.
    expect(remoteHeads).toHaveBeenCalledTimes(1);
    await expect(remoteHeads.mock.results[0]?.value).rejects.toMatchObject({ code: "git_failed" });
    expect(h.prService.store.get(file, 7)?.remoteHeadSha).toBe(repo.head);
  });

  it("holds no lock while reading heads, and keeps the head a refresh stored meanwhile", async () => {
    const { h, repo } = await start((r) => [OPEN(r)]);
    const agent = await h.open();
    await openPr(h, agent.id, 7);
    const file = fileOf(h, agent.id);
    const actual = await vi.importActual<typeof import("../git/pr.ts")>("../git/pr.ts");
    let read!: () => void;
    let release!: () => void;
    const wasRead = new Promise<void>((resolve) => {
      read = resolve;
    });
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    vi.mocked(remotePrHeads).mockImplementationOnce(async (cwd, numbers) => {
      const heads = await actual.remotePrHeads(cwd, numbers);
      read();
      await gate;
      return heads;
    });
    const polling = h.prService.poll(h.manager.require(agent.id));
    await wasRead;

    const pushed = pushToPr(repo, h.root);
    expect((await refreshPr(h, agent.id, 7)).status).toBe(200);
    release();
    await polling;
    expect(h.prService.store.get(file, 7)).toMatchObject({
      headSha: pushed,
      remoteHeadSha: pushed,
    });
  });

  it("polls on turn ends at most every 30 seconds, deferring the rest to the interval's end", async () => {
    const { h } = await start((r) => [OPEN(r)]);
    const opened = await h.open();
    await openPr(h, opened.id, 7);
    await h.idle(opened.id);
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] });
    try {
      vi.setSystemTime(Date.now() + 60_000);
      const poll = vi.spyOn(h.prService, "poll");
      h.prService.onTurnEnd(opened.id);
      await poll.mock.results[0]?.value;
      h.prService.onTurnEnd(opened.id);
      vi.advanceTimersByTime(29_000);
      h.prService.onTurnEnd(opened.id);
      expect(poll).toHaveBeenCalledTimes(1);
      // The last turn ended within the interval, and is still followed by a poll.
      vi.advanceTimersByTime(1_000);
      expect(poll).toHaveBeenCalledTimes(2);
      await poll.mock.results[1]?.value;
    } finally {
      vi.useRealTimers();
    }
  });

  it("drops a deferred turn-end poll once the agent moved to another session or is gone", async () => {
    const { h } = await start((r) => [OPEN(r)]);
    const opened = await h.open();
    await openPr(h, opened.id, 7);
    await h.idle(opened.id);
    const withPrs = fileOf(h, opened.id);
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] });
    try {
      vi.setSystemTime(Date.now() + 60_000);
      const poll = vi.spyOn(h.prService, "poll");
      h.prService.onTurnEnd(opened.id);
      await poll.mock.results[0]?.value;
      // Deferred, then the agent goes before the timer fires.
      h.prService.onTurnEnd(opened.id);
      const get = vi.spyOn(h.manager, "get").mockReturnValue(undefined);
      vi.advanceTimersByTime(30_000);
      expect(poll).toHaveBeenCalledTimes(1);
      get.mockRestore();

      // Deferred, then the conversation moves to a new session before the timer fires.
      h.prService.onTurnEnd(opened.id);
      expect(poll).toHaveBeenCalledTimes(2);
      await poll.mock.results[1]?.value;
      h.prService.onTurnEnd(opened.id);
      expect((await h.rpc(opened.id, { type: "new_session" })).status).toBe(200);
      expect(fileOf(h, opened.id)).not.toBe(withPrs);
      vi.advanceTimersByTime(30_000);
      expect(poll).toHaveBeenCalledTimes(2);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("prompts naming PRs", () => {
  it("go to the agent as written, opening nothing", async () => {
    const { h, ghCalls } = await start((r) => [OPEN(r)]);
    const agent = await h.open();
    await send(h, agent.id, "Look at #7");
    expect(await userMessages(h, agent.id)).toEqual(["Look at #7"]);
    expect(ghCalls()).toEqual([]);
    expect(h.prService.store.current()).toEqual({});
  });

  it("let a new conversation open a PR right after its first message", async () => {
    const { h } = await start((r) => [OPEN(r)]);
    const opened = await h.json<{ agent: AgentInfo }>("POST", "/api/agents", { cwd: h.project });
    const id = opened.body.agent.id;
    expect((await h.rpc(id, { type: "prompt", message: "Start with #7" })).status).toBe(200);
    expect((await openPr(h, id, 7)).status).toBe(200);
    await h.idle(id);
    const file = fileOf(h, id);
    expect(await userMessages(h, id)).toEqual(["Start with #7"]);

    // pi writes a new session's file only with its first reply: the agent holding it keeps it.
    rmSync(file);
    await h.prService.store.prune();
    expect(h.prService.store.list(file)).toHaveLength(1);
  });
});

describe("open PRs follow the session", () => {
  it("copies the list to clones", async () => {
    const { h } = await start((r) => [OPEN(r), MERGED(r)]);
    const agent = await h.open();
    await openPr(h, agent.id, 7);
    await openPr(h, agent.id, 8);
    const original = fileOf(h, agent.id);

    expect((await h.rpc(agent.id, { type: "clone" })).status).toBe(200);
    const cloned = fileOf(h, agent.id);
    expect(cloned).not.toBe(original);
    expect(h.prService.store.list(cloned)).toEqual(h.prService.store.list(original));
  });

  it("allows tree navigation and forks with open PRs", async () => {
    const { h } = await start((r) => [OPEN(r)]);
    const agent = await h.open();
    await openPr(h, agent.id, 7);
    await send(h, agent.id, "Look at #7");
    const firstUser = async () =>
      (await h.snapshot(agent.id)).transcript.entries.find(
        (e) => e.type === "message" && e.message.role === "user",
      )?.id as string;
    const navigated = await h.json<ErrorEnvelope>("POST", `/api/agents/${agent.id}/tree/navigate`, {
      entryId: await firstUser(),
      summarize: false,
    });
    expect(navigated.status).toBe(200);
    const prompt = await h.rpc(agent.id, {
      type: "prompt",
      message: `/pi-code-tree ${JSON.stringify({ entryId: await firstUser() })}`,
    });
    expect(prompt.status).toBe(200);
    const forked = await h.rpc(agent.id, { type: "fork", entryId: await firstUser() });
    expect(forked.status).toBe(200);
  });

  it("reports a clone as done even when copying the list fails", async () => {
    const { h } = await start((r) => [OPEN(r)]);
    const agent = await h.open();
    await openPr(h, agent.id, 7);
    const original = fileOf(h, agent.id);
    vi.spyOn(h.prService.store, "copy").mockRejectedValue(new Error("disk full"));
    vi.spyOn(console, "warn").mockImplementation(() => {});
    expect((await h.rpc(agent.id, { type: "clone" })).status).toBe(200);
    expect(fileOf(h, agent.id)).not.toBe(original);
  });

  it("drops the list and its refs when the session is deleted", async () => {
    const { h } = await start((r) => [OPEN(r)]);
    const agent = await h.open();
    await openPr(h, agent.id, 7);
    const file = fileOf(h, agent.id);
    const client = h.stream();
    const res = await h.api("DELETE", "/api/sessions", { file });
    expect(res.status).toBe(204);
    await client.waitFor((f) => f.type === "prs" && f.prs[file] === undefined);
    await h.prService.store.prune();
    expect(prRefs(h.project)).toEqual([]);
  });
});
