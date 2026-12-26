/**
 * Prints, as JSON, what the web client's sidebar makes of random agents, sessions, layouts, pins and branches:
 * `{ source, shown }[]`, `OVERVIEWS` of them. `tests/oracle.rs` compares.
 */
import "./web.ts";
import type {
  AgentInfo,
  RepoLayout,
  SidebarView,
  StreamedSession,
} from "../../protocol/src/types.ts";

const model = await import("../../web/src/features/sidebar/sidebar-model.ts");
const { buildSidebarList, nestsCheckouts } = await import(
  "../../web/src/features/sidebar/sidebar-list.ts"
);
const { rowMeta } = await import("../../web/src/features/catalog/inbox-filter.ts");
const { agentStatus } = await import("../../web/src/lib/agent-status.ts");

// The same numbers every time.
let state = 7;
const random = (below: number) => {
  state = (state * 48271) % 2147483647;
  return state % below;
};
const chance = (percent: number) => random(100) < percent;
const pick = <T>(items: readonly T[]) => items[random(items.length)] as T;
const maybe = <K extends string, T>(percent: number, key: K, value: T) =>
  (chance(percent) ? { [key]: value } : {}) as { [P in K]?: T };

const contained = (repo: string, main = "main") => ({
  repo,
  main: `${repo}/${main}`,
  worktrees: repo,
  folders: [repo, `${repo}/${main}`, `${repo}/fix`, `${repo}/gone`],
});
const beside = (repo: string) => ({
  repo,
  main: repo,
  worktrees: `${repo}.worktrees`,
  folders: [repo, `${repo}.worktrees/fix`, `${repo}.worktrees/main`],
});
const REPOS = [
  contained("/w/app"),
  contained("/x/app", "master"),
  beside("/w/tool10"),
  beside("/w/Tool9"),
  contained("/w/tool-9"),
  beside("/z/app"),
];
const PLAIN = ["/w/notes", "/y/notes/", "/", "/w/app/fix/src", "/x"];

function layoutOf(cwd: string): RepoLayout | undefined {
  const repo = REPOS.find((repo) => repo.folders.includes(cwd));
  if (repo === undefined) return undefined;
  const { repo: path, main, worktrees } = repo;
  const role = cwd === main ? "main" : cwd === path ? "container" : "worktree";
  const missing = role === "worktree" && chance(20);
  return { repo: path, main, worktrees, role, ...(missing && { missing }) };
}

// Few of them, so that some are the same.
const time = () => (chance(5) ? "some day" : `2026-01-0${1 + random(6)}T00:00:00.000Z`);
const TITLES = ["Fix it", "Fix it, please", "Plan", "Añade una caché"];

function round() {
  const used = REPOS.filter(() => chance(60));
  const cwds = [...used.flatMap((repo) => repo.folders.filter(() => chance(70))), ...PLAIN];
  const place = () => {
    const cwd = pick(cwds);
    const layout = chance(95) ? layoutOf(cwd) : undefined;
    return { cwd, ...(layout && { layout }) };
  };
  const sessions = Array.from(
    { length: random(24) },
    (_, ix): StreamedSession => ({
      file: `/s/${String(ix).padStart(2, "0")}.jsonl`,
      id: `s${ix}`,
      createdAt: time(),
      updatedAt: "",
      ...place(),
      ...maybe(80, "lastPromptAt", time()),
      ...maybe(30, "name", pick(TITLES)),
      ...maybe(80, "firstMessage", pick(TITLES)),
      ...maybe(10, "missing", true as const),
    }),
  );
  const agents = Array.from({ length: random(9) }, (_, ix): AgentInfo => {
    // Two agents don't have the same session.
    const session = chance(70) ? sessions[ix * 2] : undefined;
    return {
      id: `a${ix}`,
      status: pick(["starting", "ready", "ready", "ready", "awaiting_trust", "exited"] as const),
      isStreaming: chance(25),
      attention: pick(["none", "none", "input", "failed", "finished"] as const),
      startedAt: time(),
      ...place(),
      ...(session && { cwd: session.cwd, sessionFile: session.file }),
      ...maybe(20, "sessionName", pick(TITLES)),
    };
  });
  const branches: Record<string, string> = {};
  for (const cwd of cwds) if (chance(40)) branches[cwd] = pick(["main", "topic/a", "fix"]);
  const pinned = REPOS.filter(() => chance(30)).map(({ repo }) => repo);
  const mains = REPOS.filter(({ repo }) => pinned.includes(repo) && chance(80));
  const sidebar: SidebarView = {
    pinned,
    collapsed: [],
    mains: Object.fromEntries(mains.map(({ repo, main }) => [repo, main])),
  };
  const keys = [...agents.map(({ id }) => id), ...sessions.map(({ file }) => file)];
  const opening = chance(30) && keys.length > 0 ? pick(keys) : null;
  return {
    source: { agents, sessions, branches, sidebar, opening },
    shown: show(agents, sessions, branches, sidebar, opening),
  };
}

function show(
  agents: AgentInfo[],
  sessions: StreamedSession[],
  branches: Record<string, string>,
  { pinned, mains }: SidebarView,
  opening: string | null,
) {
  const groups = model.buildSidebarGroups({ agents, sessions, pinned, mains });
  const { needs, active } = buildSidebarList(groups, {
    filter: "all",
    statusOf: (row) => agentStatus(row.agent, row.key === opening),
  });
  const folders = groups.flatMap(model.groupFolders);
  const listed = ({ row, folder }: (typeof needs)[number]) => [row.key, folder];
  return {
    groups: groups.map((group) => ({
      path: group.kind === "repo" ? group.repo : group.cwd,
      label: group.label,
      nests: group.kind === "repo" && nestsCheckouts(group),
      marks: model.hiddenMarks(model.allRows(group)),
      folders: model.groupFolders(group).map((folder) => ({
        cwd: folder.cwd,
        label: folder.label,
        kind: folder.kind,
        missing: folder.missing,
        branch: model.liveBranch(branches, folder.cwd, folder.rows) ?? null,
        canStartIn: model.canStartIn(folder),
        rows: folder.rows.map((row) => row.key),
      })),
    })),
    needs: needs.map(listed),
    active: active.map(listed),
    running: model.activeRows(groups).map((row) => [row.key, row.project]),
    rows: folders
      .flatMap(({ rows }) => rows)
      .map((row) => {
        const status = agentStatus(row.agent, row.key === opening);
        const meta = rowMeta({ row, status, folder: "outside" }, branches);
        return {
          key: row.key,
          title: row.title,
          status,
          file: row.sessionFile ?? null,
          recency: row.recency,
          openable: model.rowOpenable(row),
          lead: meta.status?.text ?? null,
          rest: meta.rest,
        };
      }),
    // Which of the folders at a path is meant.
    found: folders.map(({ cwd }) => model.folderOf(groups, cwd)?.kind),
  };
}

const rounds = Number(process.env.OVERVIEWS ?? 300);
process.stdout.write(JSON.stringify(Array.from({ length: rounds }, round)));
