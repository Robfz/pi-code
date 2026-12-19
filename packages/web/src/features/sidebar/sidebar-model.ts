/**
 * Sidebar rows and groups (`docs/design/05-desktop.md`, "Sidebar"; `06-worktrees.md`): every agent
 * in the registry plus the sessions no agent holds, grouped by `groupListing`, pinned repos first.
 */

import {
  type AgentInfo,
  compareRecency,
  type Recency,
  type RepoLayout,
  recencyOf,
  type StreamedSession,
} from "@pi-code/protocol";
import {
  agentLayout,
  agentRecency,
  type FolderGroup,
  groupListing,
  type ListingGroup,
  type RepoGroup,
  type WorktreeGroup,
} from "@/features/catalog/listing-groups";
import { type AgentStatusKind, agentStatus } from "@/lib/agent-status";
import { isLive, isWorking } from "@/lib/agents";
import type { LiveOverview } from "@/store/live-registry";

interface RowBase {
  /** Agent id, or the session file for session rows. */
  key: string;
  title: string;
  cwd: string;
  layout?: RepoLayout;
  /** The latest scan found the folder gone. */
  missing?: true;
  /** The session's last prompt, else its creation (an agent's start before its file exists). */
  recency: Recency;
  /**
   * The conversation's creation (epoch ms): its session's, else, before an agent's session file
   * is listed, the agent's start. The tabs' order.
   */
  createdAt: number;
}

/** An agent's row, exited agents included. */
export interface AgentRow extends RowBase {
  agent: AgentInfo;
  /** The agent's session file, once pi has written one. */
  sessionFile?: string;
}

/** A session no agent holds. */
export interface SessionRow extends RowBase {
  agent?: undefined;
  /** The session file to resume from this row. */
  sessionFile: string;
}

export type SidebarRow = AgentRow | SessionRow;

export type SidebarGroup = ListingGroup<SidebarRow>;

/** A conversation's displayed title: its name, else its session's name or first prompt. */
export function conversationTitle(
  name: string | undefined,
  session: Pick<StreamedSession, "name" | "firstMessage"> | undefined,
): string {
  return name ?? session?.name ?? session?.firstMessage ?? "New conversation";
}

/** Case-insensitive substring match on an agent row's displayed title and cwd path. */
export function agentMatches(row: Pick<SidebarRow, "title" | "cwd">, query: string): boolean {
  const q = query.toLowerCase();
  return row.title.toLowerCase().includes(q) || row.cwd.toLowerCase().includes(q);
}

/** The folder's branch, while one of its rows is a live agent. */
export function liveBranch(
  branches: Record<string, string>,
  cwd: string,
  rows: readonly SidebarRow[],
): string | undefined {
  return rows.some((row) => row.agent !== undefined && isLive(row.agent))
    ? branches[cwd]
    : undefined;
}

/** Attention statuses, most urgent first. */
const URGENCY: readonly AgentStatusKind[] = ["input", "failed", "finished"];

/**
 * The aggregate status marks of `rows`, as a folder, checkout or repo row shows them: Working
 * while one of them is streaming or starting, then the most urgent status among Needs input,
 * Failed and Finished (each row's as `agentStatus` reads it).
 */
export function hiddenMarks(rows: readonly SidebarRow[]): AgentStatusKind[] {
  const agents = rows.flatMap((row) => (row.agent ? [row.agent] : []));
  const statuses = new Set(agents.map((agent) => agentStatus(agent)));
  const urgent = URGENCY.find((status) => statuses.has(status));
  return [...(agents.some(isWorking) ? (["working"] as const) : []), ...(urgent ? [urgent] : [])];
}

/** A checkout sub-group's full label: `repo/checkout`. */
export function checkoutLabel(repo: string, checkout: string): string {
  return `${repo}/${checkout}`;
}

/** Every row of a group, its checkouts' included. */
export function allRows(group: SidebarGroup): SidebarRow[] {
  return groupFolders(group).flatMap(({ rows }) => rows);
}

/** An agent's row outside its group (the Active section), with that group's label. */
export interface ActiveRow extends AgentRow {
  /** The group label, `repo/checkout` for a checkout's rows. */
  project: string;
}

/** Every agent row of `groups`, in group order. */
function agentRows(groups: readonly SidebarGroup[]): ActiveRow[] {
  return groups
    .flatMap(groupFolders)
    .flatMap(({ label, rows }) =>
      rows.flatMap((row) =>
        row.agent !== undefined ? [{ ...row, agent: row.agent, project: label }] : [],
      ),
    );
}

/**
 * The Active section: every live agent row of `groups` (so search filters it as it does them),
 * in row order (`compareRecency`).
 */
export function activeRows(groups: readonly SidebarGroup[]): ActiveRow[] {
  return agentRows(groups)
    .filter((row) => isLive(row.agent))
    .sort((a, b) => compareRecency(a.recency, b.recency));
}

/** A folder of the sidebar tree with its conversations, in row order (the latest-active first). */
export interface SidebarFolder {
  cwd: string;
  /** The group's label; a checkout's as `repo/checkout`. */
  label: string;
  kind: "folder" | "main" | "worktree" | "container";
  missing: boolean;
  rows: SidebarRow[];
}

/** A folder without its rows, as `/folder`'s history state carries it. */
export type FolderInfo = Omit<SidebarFolder, "rows">;

export function folderInfo({ rows: _rows, ...info }: SidebarFolder): FolderInfo {
  return info;
}

/** Whether two folders agree on everything but their rows. */
export function sameFolderInfo(a: FolderInfo, b: FolderInfo): boolean {
  const keys = Object.keys(a) as (keyof FolderInfo)[];
  return keys.length === Object.keys(b).length && keys.every((key) => a[key] === b[key]);
}

/** A folder group as a folder. */
export function plainFolder(group: FolderGroup<SidebarRow>): SidebarFolder {
  const { cwd, label, missing, items } = group;
  return { cwd, label, kind: "folder", missing, rows: items };
}

/** A repo's checkout as a folder, labelled `repo/checkout`. */
export function checkoutFolder(
  group: RepoGroup<SidebarRow>,
  checkout: WorktreeGroup<SidebarRow>,
): SidebarFolder {
  return {
    cwd: checkout.cwd,
    label: checkoutLabel(group.label, checkout.label),
    kind: checkout.role,
    missing: checkout.missing,
    rows: checkout.items,
  };
}

/** A repo's container folder, holding the repo's own items; never missing. */
export function containerFolder(group: RepoGroup<SidebarRow>): SidebarFolder {
  return {
    cwd: group.repo,
    label: group.label,
    kind: "container",
    missing: false,
    rows: group.items,
  };
}

/** A group's folders: its own (a folder group, or a repo's container), then each checkout. */
function groupFolders(group: SidebarGroup): SidebarFolder[] {
  return group.kind === "folder"
    ? [plainFolder(group)]
    : [
        containerFolder(group),
        ...group.worktrees.map((checkout) => checkoutFolder(group, checkout)),
      ];
}

/**
 * The folder at `cwd` in `groups`: a folder group, a checkout, or a repo's container (its own
 * items). `undefined` when no group holds it.
 */
export function folderOf(groups: readonly SidebarGroup[], cwd: string): SidebarFolder | undefined {
  for (const group of groups) {
    if (group.kind === "folder") {
      if (group.cwd === cwd) return plainFolder(group);
      continue;
    }
    // A `.worktrees` layout's main checkout is the repo folder itself: checkouts come first.
    const checkout = group.worktrees.find((worktree) => worktree.cwd === cwd);
    if (checkout) return checkoutFolder(group, checkout);
    if (group.repo === cwd) return containerFolder(group);
  }
  return undefined;
}

/**
 * Rows as tabs: by creation, oldest first, then by key, so a new one comes last and neither
 * prompting nor restarting moves any.
 */
export function tabOrder(rows: readonly SidebarRow[]): SidebarRow[] {
  return [...rows].sort(
    (a, b) => a.createdAt - b.createdAt || (a.key < b.key ? -1 : a.key > b.key ? 1 : 0),
  );
}

/** The tabs of the folder at `cwd`: its conversations in `tabOrder`. */
export function folderTabs(groups: readonly SidebarGroup[], cwd: string): SidebarRow[] {
  return tabOrder(folderOf(groups, cwd)?.rows ?? []);
}

/** Whether a conversation can start in `folder`: one on disk that isn't a container. */
export function canStartIn(folder: SidebarFolder | undefined): folder is SidebarFolder {
  return folder !== undefined && folder.kind !== "container" && !folder.missing;
}

/**
 * Whether a row opens: a live agent always does; an exited agent or a session only while its
 * folder is on disk.
 */
export function rowOpenable(row: SidebarRow): boolean {
  if (row.agent !== undefined && isLive(row.agent)) return true;
  return row.missing !== true && row.layout?.missing !== true;
}

type OverviewInput = Pick<LiveOverview, "agents" | "sessions" | "sidebar">;

let lastOverview: { input: OverviewInput; groups: SidebarGroup[] } | undefined;

/**
 * The overview's groups without a search: the sidebar's, and the source of the tabs' and the
 * conversation commands' rows. The last result is reused while `agents`, `sessions` and
 * `sidebar` stay the same objects, so every surface of one overview shares one grouping (and
 * `useLive` can select it directly). Treat the result as read-only.
 */
export function overviewGroups({ agents, sessions, sidebar }: OverviewInput): SidebarGroup[] {
  const last = lastOverview;
  if (
    last !== undefined &&
    last.input.agents === agents &&
    last.input.sessions === sessions &&
    last.input.sidebar === sidebar
  ) {
    return last.groups;
  }
  const groups = buildSidebarGroups({
    agents: Object.values(agents),
    sessions,
    pinned: sidebar.pinned,
    mains: sidebar.mains,
  });
  lastOverview = { input: { agents, sessions, sidebar }, groups };
  return groups;
}

function epochMs(iso: string): number {
  const ms = Date.parse(iso);
  return Number.isNaN(ms) ? 0 : ms;
}

const byLabel = new Intl.Collator(undefined, { sensitivity: "base", numeric: true });

export function buildSidebarGroups({
  agents,
  sessions,
  known = sessions,
  query = "",
  pinned = [],
  mains = {},
}: {
  /** Every agent in the registry. */
  agents: AgentInfo[];
  /** Session rows' source (every session, or search results). */
  sessions: StreamedSession[];
  /** Sessions to take agent titles, recency, layout and `missing` from. */
  known?: StreamedSession[];
  /** When set, only agent rows that `agentMatches` it are shown. */
  query?: string;
  /**
   * Pinned repos (`RepoLayout.repo` paths): listed first, by label. Without a query, a pinned
   * repo with no rows still gets its group.
   */
  pinned?: readonly string[];
  /**
   * Pinned repo → its main checkout. Without a query, every repo group gets its main checkout's
   * sub-group, even empty; its main comes from its rows' layout, else from here.
   */
  mains?: Readonly<Record<string, string>>;
}): SidebarGroup[] {
  const byFile = new Map(known.map((session) => [session.file, session]));
  // Built from every agent, shown or not: a held session never gets its own row.
  const held = new Set(agents.flatMap((agent) => (agent.sessionFile ? [agent.sessionFile] : [])));

  const agentRows: AgentRow[] = agents.map((agent) => {
    const session = agent.sessionFile ? byFile.get(agent.sessionFile) : undefined;
    const layout = agentLayout(agent, session);
    return {
      key: agent.id,
      title: conversationTitle(agent.sessionName, session),
      cwd: agent.cwd,
      ...(layout ? { layout } : {}),
      ...(session?.missing ? { missing: true } : {}),
      recency: agentRecency(agent, session),
      createdAt: epochMs(session?.createdAt ?? agent.startedAt),
      agent,
      ...(agent.sessionFile ? { sessionFile: agent.sessionFile } : {}),
    };
  });
  const rows: SidebarRow[] =
    query === "" ? agentRows : agentRows.filter((row) => agentMatches(row, query));
  for (const session of sessions) {
    if (held.has(session.file)) continue;
    rows.push({
      key: session.file,
      title: conversationTitle(undefined, session),
      cwd: session.cwd,
      ...(session.layout ? { layout: session.layout } : {}),
      ...(session.missing ? { missing: true } : {}),
      recency: recencyOf(session),
      createdAt: epochMs(session.createdAt),
      sessionFile: session.file,
    });
  }

  const groups = groupListing(
    rows,
    {
      cwd: (row) => row.cwd,
      layout: (row) => row.layout,
      recency: (row) => row.recency,
      missing: (row) => row.missing === true,
    },
    query === "" ? { repos: pinned, mains } : {},
  );
  const isPinned = new Set(pinned);
  const top = groups
    .filter((group) => group.kind === "repo" && isPinned.has(group.repo))
    .sort((a, b) => byLabel.compare(a.label, b.label));
  return [...top, ...groups.filter((group) => !top.includes(group))];
}
