/**
 * PR review (design/10-pr-review.md): each conversation's open PRs. A PR is fetched through `gh`
 * and `git` without a checkout, its base and head pinned, and stored in the conversation's list
 * by session file. Opening, closing and refreshing a PR tell the agent nothing: pi-code never
 * sends the agent PR context. Polling reads the PRs' heads on `origin` for newer pushes.
 */
import type { PrAttachment } from "@pi-code/protocol";
import type { Agent, AgentManager } from "../agents/agent-manager.ts";
import { ApiError } from "../errors.ts";
import { requireWorkTree } from "../git/git.ts";
import { fetchPr, gitCommonDir, originRepo, pinBase, remotePrHeads } from "../git/pr.ts";
import { KeyedLock } from "../keyed-lock.ts";
import { PrStore, prView, type StoredPr } from "../store/pr-store.ts";
import { type GhRunner, type PrView, runGh, viewPr } from "./github.ts";

/** The least time between two polls of a conversation started by its turns. */
const TURN_POLL_INTERVAL_MS = 30_000;

export interface PrServiceDeps {
  /** Where the store keeps `prs.json`. */
  dataDir: string;
  /**
   * The agents: the store keeps the list of a session file one holds, and `onTurnEnd` finds the
   * agent to poll.
   */
  agents: () => Pick<AgentManager, "get" | "ownerOf">;
  /** Default: the real `gh`. */
  gh?: GhRunner;
}

/** A PR just fetched: its `gh` view and pinned commits. */
interface Fetched {
  view: PrView;
  baseSha: string;
  headSha: string;
}

/** The repository a folder's PRs come from. */
interface Origin {
  repo: string;
  gitDir: string;
}

export class PrService {
  readonly store: PrStore;
  private readonly agents: PrServiceDeps["agents"];
  private readonly gh: GhRunner;
  /** Opens, closes, refreshes and polls run one at a time per session file. */
  private readonly locks = new KeyedLock();
  /** Polls in flight by session file, so repeated triggers share one. */
  private readonly polls = new Map<string, Promise<void>>();
  /** When each session file's last poll was asked for (`Date.now()`). */
  private readonly polledAt = new Map<string, number>();
  /** Polls deferred by `onTurnEnd` to the end of the interval, by session file. */
  private readonly deferred = new Map<string, NodeJS.Timeout>();

  constructor(deps: PrServiceDeps) {
    this.agents = deps.agents;
    this.store = new PrStore(deps.dataDir, {
      keep: (file) => deps.agents().ownerOf(file) !== undefined,
    });
    this.gh = deps.gh ?? runGh;
  }

  /**
   * Opens PR `number` in the agent's conversation: fetched, pinned and added to its list. A PR
   * already open is returned as stored. Throws `not_a_git_repo`, `not_a_github_repo`,
   * `pr_not_found` (an issue's number included), `gh_failed`, `git_failed`, or `agent_busy` when
   * the agent has no session file yet.
   */
  async openPr(agent: Agent, number: number): Promise<PrAttachment> {
    const file = await sessionFileOf(agent);
    return this.locks.run(file, async () => {
      const stored = this.store.get(file, number);
      if (stored !== undefined) return prView(stored);
      const { repo, gitDir } = await origin(agent.cwd);
      const pr = entry(await this.fetch(agent.cwd, repo, number), repo, gitDir);
      await this.store.put(file, [pr]);
      return prView(pr);
    });
  }

  /** Closes PR `number` in the agent's conversation. */
  async closePr(agent: Agent, number: number): Promise<void> {
    const file = await sessionFileOf(agent);
    await this.locks.run(file, () => this.store.remove(file, number));
  }

  /**
   * Re-fetches PR `number` of the agent's conversation (title, description, state), pins its
   * base and head again and stores them. Throws `pr_not_found` when the PR isn't open in the
   * conversation, and the errors of `openPr`.
   */
  async refreshPr(agent: Agent, number: number): Promise<PrAttachment> {
    const file = await sessionFileOf(agent);
    return this.locks.run(file, async () => {
      const previous = this.store.get(file, number);
      if (previous === undefined) {
        throw new ApiError("pr_not_found", `PR #${number} isn't open in this conversation`);
      }
      const fetched = await this.fetch(agent.cwd, previous.repo, number);
      const pr = entry(fetched, previous.repo, previous.gitDir);
      await this.store.put(file, [pr]);
      return prView(pr);
    });
  }

  /**
   * Reads the heads of the conversation's PRs on `origin` (one `git ls-remote`) and stores those
   * that moved, which marks them Outdated. Merged PRs are skipped; failures are silent.
   * Concurrent calls for a conversation share one poll.
   *
   * `ls-remote` runs outside the session lock, so opens and refreshes don't wait for `origin`; a PR
   * stored anew meanwhile (refreshed, say, its head possibly newer than the one read) keeps its
   * head.
   */
  poll(agent: Pick<Agent, "cwd" | "sessionFile">): Promise<void> {
    const file = agent.sessionFile;
    if (file === undefined) return Promise.resolve();
    const polled = new Map(
      this.store
        .list(file)
        .filter((pr) => pr.state !== "merged")
        .map((pr) => [pr.number, pr.remoteHeadSha]),
    );
    if (polled.size === 0) return Promise.resolve();
    this.polledAt.set(file, Date.now());
    const running = this.polls.get(file);
    if (running) return running;
    const poll = remotePrHeads(agent.cwd, [...polled.keys()])
      .then((heads) =>
        this.locks.run(file, () =>
          this.store.update(file, (pr) => {
            const head = heads.get(pr.number);
            return head === undefined ||
              head === pr.remoteHeadSha ||
              pr.remoteHeadSha !== polled.get(pr.number)
              ? pr
              : { ...pr, remoteHeadSha: head };
          }),
        ),
      )
      .catch(() => {})
      .finally(() => this.polls.delete(file));
    this.polls.set(file, poll);
    return poll;
  }

  /**
   * Polls the agent's PRs after its turns, at most every `TURN_POLL_INTERVAL_MS` (a turn ends with
   * every model step): the pipeline's `onTurnEnd` hook. A turn ending sooner defers its poll to
   * the end of the interval, so the run's last turn (a push, say) is always followed by one.
   */
  readonly onTurnEnd = (agentId: string): void => {
    const agent = this.agents().get(agentId);
    const file = agent?.sessionFile;
    if (agent === undefined || file === undefined || this.deferred.has(file)) return;
    const wait = (this.polledAt.get(file) ?? 0) + TURN_POLL_INTERVAL_MS - Date.now();
    if (wait <= 0) {
      void this.poll(agent);
      return;
    }
    const timer = setTimeout(() => {
      this.deferred.delete(file);
      const current = this.agents().get(agentId);
      if (current?.sessionFile === file) void this.poll(current);
    }, wait);
    timer.unref();
    this.deferred.set(file, timer);
  };

  /** Cancels the deferred polls. */
  close(): void {
    for (const timer of this.deferred.values()) clearTimeout(timer);
    this.deferred.clear();
  }

  /**
   * Fetches the PR's metadata and pins its base and head: the head as fetched from
   * `refs/pull/<n>/head` (what `poll` compares), which may be newer than gh's `headRefOid`.
   */
  private async fetch(cwd: string, repo: string, number: number): Promise<Fetched> {
    const view = await viewPr(this.gh, cwd, repo, number);
    const { headSha, baseTip } = await fetchPr(cwd, view.number, view.baseRefName);
    const baseSha = await pinBase(cwd, {
      state: view.state,
      baseTip,
      baseRefOid: view.baseRefOid,
      headSha,
    });
    return { view, baseSha, headSha };
  }
}

/**
 * The repository of the folder's `origin`. Throws `not_a_git_repo` or `not_a_github_repo`.
 */
async function origin(cwd: string): Promise<Origin> {
  await requireWorkTree(cwd);
  const [repo, gitDir] = await Promise.all([originRepo(cwd), gitCommonDir(cwd)]);
  return { repo, gitDir };
}

/** The stored entry of a fetched PR. */
function entry({ view, baseSha, headSha }: Fetched, repo: string, gitDir: string): StoredPr {
  return {
    repo,
    number: view.number,
    title: view.title,
    body: view.body,
    url: view.url,
    state: view.state,
    baseRefName: view.baseRefName,
    headRefName: view.headRefName,
    baseSha,
    headSha,
    remoteHeadSha: headSha,
    gitDir,
  };
}

/**
 * The agent's session file. pi reports it once the agent is initialized (before writing the file,
 * which it does with the first reply), so a request right after opening the agent waits for that.
 * Throws `agent_busy` when it has none.
 */
async function sessionFileOf(agent: Agent): Promise<string> {
  if (agent.sessionFile === undefined) await agent.pipeline.enqueue(() => {});
  const file = agent.sessionFile;
  if (file === undefined) throw new ApiError("agent_busy", "the agent has no session yet");
  return file;
}
