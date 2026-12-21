import type { SidebarPatch } from "@pi-code/protocol";
import { Link, useParams } from "@tanstack/react-router";
import {
  ChevronRightIcon,
  GitBranchIcon,
  LoaderIcon,
  PinIcon,
  PlusIcon,
  SearchIcon,
  SlidersHorizontalIcon,
  SquarePenIcon,
  XIcon,
} from "lucide-react";
import { memo, type ReactNode, useMemo, useState } from "react";
import { toast } from "sonner";
import { useShallow } from "zustand/react/shallow";
import { StatusDot, StatusMark } from "@/components/agent-status";
import { ConversationRowContent, conversationRowClass } from "@/components/conversation-row";
import { RoundButton } from "@/components/round-button";
import { Button } from "@/components/ui/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import {
  FILTER_LABEL,
  INBOX_FILTERS,
  type InboxFilter,
  type InboxRow,
} from "@/features/catalog/inbox-filter";
import { FILTER_ICON, RowMeta } from "@/features/catalog/inbox-filter-ui";
import { ConversationOpener, useOpenConversation } from "@/features/catalog/open-conversation";
import { ProjectPicker } from "@/features/catalog/project-picker";
import { useOpenAgent } from "@/features/catalog/use-open-agent";
import { DeleteButton } from "@/features/sessions/delete-conversation";
import {
  ListingGroupIcon,
  type ListingGroupKind,
  MissingMark,
  NewWorktreeButton,
  RemoveWorktreeButton,
} from "@/features/worktrees/worktree-actions";
import { type AgentStatusKind, agentStatus } from "@/lib/agent-status";
import { isLive } from "@/lib/agents";
import { errorMessage } from "@/lib/api";
import { formatRelative } from "@/lib/time";
import { RELATIVE_TIME_TICK_MS, useNow } from "@/lib/use-now";
import { cn } from "@/lib/utils";
import { useLive, useLiveRegistry } from "@/store/context";
import { useUiPrefs } from "@/store/ui-prefs";
import { CONNECTION_LABEL, ConnectionIndicator } from "./connection-indicator";
import { useSelectFolder } from "./select-folder";
import { buildSidebarList, nestsCheckouts, type SidebarListGroup } from "./sidebar-list";
import {
  canStartIn,
  checkoutFolder,
  checkoutLabel,
  hiddenMarks,
  liveBranch,
  plainFolder,
  type SidebarFolder,
  type SidebarGroup,
  type SidebarRow,
} from "./sidebar-model";
import { useOverviewGroups } from "./use-overview";

const FILTER_TONE: Record<InboxFilter, string> = {
  all: "text-muted-foreground",
  working: "text-brand-text",
  input: "text-status-input-text",
  done: "text-status-done-text",
};

/**
 * A filter chip (mockup `.ds-filters .chip`): the inbox tile's icon in its tone and the count;
 * selected, the accent-soft fill with the icon and count in the accent text.
 */
function FilterChip({
  filter,
  count,
  selected,
  onSelect,
}: {
  filter: InboxFilter;
  count: number;
  selected: boolean;
  onSelect(): void;
}) {
  const Icon = FILTER_ICON[filter];
  return (
    <button
      type="button"
      aria-pressed={selected}
      aria-label={`${FILTER_LABEL[filter]}, ${count}`}
      title={FILTER_LABEL[filter]}
      onClick={onSelect}
      className={cn(
        "flex h-(--chip-h) min-w-0 flex-1 basis-0 items-center justify-center gap-2 rounded-full px-2 text-meta outline-none transition-colors duration-(--t-fast) focus-visible:ring-2 focus-visible:ring-ring/50",
        selected
          ? "bg-brand-soft text-brand-text"
          : "bg-chip text-foreground hover:bg-[color-mix(in_oklab,var(--chip),var(--foreground)_6%)]",
      )}
    >
      <Icon
        aria-hidden
        className={cn(
          "size-(--ic-meta) shrink-0",
          selected ? "text-brand-text" : FILTER_TONE[filter],
        )}
      />
      <b className="font-semibold tabular-nums">{count}</b>
    </button>
  );
}

/**
 * The search field (mockup `.jump`): its icon and text on the rows' status and title columns. It
 * filters the conversations by title as you type; Escape or × clears it.
 */
function SearchField({ value, onChange }: { value: string; onChange(value: string): void }) {
  return (
    <div className="relative flex h-(--btn) min-w-0 flex-1 items-center rounded-full bg-chip text-muted-foreground transition-colors focus-within:ring-2 focus-within:ring-ring/50 hover:bg-[color-mix(in_oklab,var(--chip),var(--foreground)_6%)]">
      <SearchIcon aria-hidden className="pointer-events-none absolute left-2 size-(--ic-row)" />
      <input
        type="search"
        aria-label="Search conversations"
        placeholder="Search or jump…"
        value={value}
        onChange={(event) => onChange(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === "Escape" && value !== "") {
            event.preventDefault();
            onChange("");
          }
        }}
        className="h-full min-w-0 flex-1 rounded-full bg-transparent pr-8 pl-9 text-sm text-foreground outline-none placeholder:text-muted-foreground [&::-webkit-search-cancel-button]:hidden"
      />
      {value !== "" && (
        <button
          type="button"
          aria-label="Clear search"
          onClick={(event) => {
            onChange("");
            (event.currentTarget.previousElementSibling as HTMLElement | null)?.focus();
          }}
          className="absolute right-1.5 flex size-6 items-center justify-center rounded-full outline-none hover:bg-chip focus-visible:ring-2 focus-visible:ring-ring/50"
        >
          <XIcon aria-hidden className="size-3.5" />
        </button>
      )}
    </div>
  );
}

/**
 * One conversation (mockup `.ds-list .session-row`), opening it (`ConversationOpener`): the shared
 * two-line row (`ConversationRowContent`), or with Compact density one line of status, title and
 * time. The current one takes an accent tint, the hovered one a neutral one. Its `×` (Delete)
 * takes the time's place with a fine pointer on the current, hovered or focused row, and shows
 * beside it on touch. Memoised, its props kept stable: the minute tick re-renders only the rows
 * whose time changes, a search or filter only the rows it adds.
 */
const ConversationItem = memo(function ConversationItem({
  row,
  status,
  outside,
  branches,
  folder,
  time,
  current,
  compact,
  busy,
  onOpen,
}: {
  row: SidebarRow;
  status: AgentStatusKind;
  /** The row's group label where it's listed outside its group, in its meta line. */
  outside?: string | undefined;
  branches: Record<string, string>;
  /** The row's folder label, in the `×`'s name. */
  folder: string;
  /** The row's recency as shown ("2m"). */
  time: string;
  current: boolean;
  compact: boolean;
  /** A restart, resume or new conversation runs: opening is off, the `×` stays. */
  busy: boolean;
  onOpen(row: SidebarRow): void;
}) {
  const hideTime = current
    ? "pointer-fine:[&_time]:invisible"
    : "pointer-fine:group-hover/row:[&_time]:invisible pointer-fine:group-has-focus-visible/row:[&_time]:invisible";
  return (
    <li
      data-testid="sidebar-row"
      className={cn(
        "group/row relative rounded-12 transition-colors duration-(--t-fast)",
        current ? "bg-[color-mix(in_oklab,var(--brand)_14%,var(--fill))]" : "hover:bg-chip",
      )}
    >
      <ConversationOpener
        row={row}
        busy={busy}
        current={current}
        className={cn(
          conversationRowClass,
          "rounded-12 active:bg-transparent focus-visible:bg-transparent focus-visible:ring-2 focus-visible:ring-ring/50 pointer-coarse:pr-9",
          compact && "items-center py-0 min-h-(--row-1)",
          hideTime,
        )}
        onOpen={onOpen}
      >
        {compact ? (
          <>
            <span className="flex w-4 shrink-0 justify-center">
              <StatusDot status={status} />
            </span>
            <span
              data-testid="conversation-row-title"
              className="min-w-0 flex-1 truncate text-sm font-medium"
            >
              {row.title}
            </span>
            <time
              dateTime={new Date(row.recency.at).toISOString()}
              className="shrink-0 text-micro text-faint-foreground tabular-nums"
            >
              {time}
            </time>
          </>
        ) : (
          <ConversationRowContent
            status={status}
            title={row.title}
            meta={<RowMeta row={row} status={status} folder={outside} branches={branches} />}
            at={row.recency.at}
            time={time}
          />
        )}
      </ConversationOpener>
      <DeleteButton
        title={row.title}
        folder={folder}
        agent={row.agent}
        file={row.sessionFile}
        className={cn(
          "absolute right-1.5 transition-none",
          compact ? "inset-y-0 my-auto" : "bottom-1.5",
          !current && "pointer-fine:not-group-hover/row:not-group-has-focus-visible/row:opacity-0",
        )}
      />
    </li>
  );
});

/** Hover-revealed on a fine pointer: a section's or checkout's actions. */
const revealed =
  "pointer-fine:opacity-0 pointer-fine:group-hover/label:opacity-100 pointer-fine:group-focus-within/label:opacity-100";

/** A group or checkout label's branch, missing mark and aggregate marks. */
function LabelExtras({
  branch,
  missing = false,
  marks = [],
}: {
  branch?: string | undefined;
  missing?: boolean | undefined;
  marks?: readonly AgentStatusKind[];
}) {
  return (
    <>
      {/* The branch gives way first; the label truncates only once the branch is gone. */}
      {branch !== undefined && (
        <span
          className="flex min-w-0 shrink-1000 items-center gap-1 overflow-hidden font-normal text-faint-foreground"
          title="Branch"
        >
          <GitBranchIcon aria-hidden className="size-3 shrink-0" />
          <span className="truncate">{branch}</span>
        </span>
      )}
      {missing && (
        <span className="font-normal text-faint-foreground">
          <MissingMark />
        </span>
      )}
      {marks.map((status) => (
        <span key={status} className="flex shrink-0 items-center">
          <StatusMark status={status} />
        </span>
      ))}
    </>
  );
}

const labelRow =
  "flex min-h-8 min-w-0 flex-1 items-center gap-3 rounded-12 px-(--row-pad-x) text-left text-meta outline-none focus-visible:ring-2 focus-visible:ring-ring/50 disabled:opacity-70";

/**
 * A section label (mockup `.sec`): the group's icon on the rows' status column, its label in
 * small muted semibold on their title column. Its title collapses the group (a missing folder's
 * stays static); with `current` (collapsed over the current conversation) it takes the current
 * row's tint. `actions` follow, shown on hover with a fine pointer.
 */
function GroupSection({
  kind,
  label,
  path,
  collapsed,
  onToggle,
  current,
  extras,
  actions,
  children,
}: {
  kind: ListingGroupKind;
  label: string;
  /** The label's tooltip. */
  path: string;
  collapsed: boolean;
  onToggle?: (() => void) | undefined;
  current: boolean;
  extras?: ReactNode;
  actions?: ReactNode;
  children: ReactNode;
}) {
  const title = (
    <>
      <span className="flex w-4 shrink-0 justify-center">
        <ListingGroupIcon kind={kind} />
      </span>
      <span data-testid="sidebar-folder-label" className="min-w-0 truncate" title={path}>
        {label}
      </span>
      {extras}
    </>
  );
  return (
    <Collapsible open={!collapsed} onOpenChange={onToggle} asChild>
      <li data-testid="sidebar-group" className="mt-3 flex flex-col">
        <div
          data-testid="sidebar-folder"
          className={cn(
            "group/label flex min-w-0 items-center rounded-12 font-semibold text-muted-foreground",
            current && "bg-[color-mix(in_oklab,var(--brand)_14%,var(--fill))] text-foreground",
          )}
        >
          {onToggle ? (
            <CollapsibleTrigger
              aria-current={current ? "page" : undefined}
              className={cn(labelRow, "group/header cursor-pointer")}
            >
              {title}
              <ChevronRightIcon
                aria-hidden
                className={cn(
                  "size-3 shrink-0 text-faint-foreground transition-[opacity,transform] duration-150 group-data-[state=open]/header:rotate-90",
                  !collapsed &&
                    "opacity-0 group-hover/label:opacity-100 group-focus-visible/header:opacity-100",
                )}
              />
            </CollapsibleTrigger>
          ) : (
            <div className={labelRow}>{title}</div>
          )}
          {actions && <div className="flex shrink-0 items-center pr-1">{actions}</div>}
        </div>
        {/* The 2px bleed keeps the rows' focus rings clear of the clip the animation needs. */}
        <CollapsibleContent className="-m-0.5 overflow-hidden p-0.5 duration-150 data-[state=closed]:animate-collapsible-up data-[state=open]:animate-collapsible-down">
          <ul className="flex flex-col pt-1 pl-3">{children}</ul>
        </CollapsibleContent>
      </li>
    </Collapsible>
  );
}

/**
 * The desktop sidebar (`docs/design/05-desktop.md`, "Sidebar"; mockup screen E), on the shell's
 * backdrop: the search field (titles, as you type) and New conversation (the project picker);
 * the four filter chips with their counts, as the phone inbox's tiles (`buildSidebarList`); then
 * Needs you, the rows needing input or failed; Active, the other live agents' rows; and the
 * overview's groups in their order with the rest: a plain folder's conversations under its
 * label ("+" starts one there); a repo's under its label (Pin, New worktree, and "+" for a repo
 * with only its main checkout), its legacy container conversations first, then, with linked
 * worktrees, each checkout's row (selecting it opens its latest-active conversation,
 * `useSelectFolder`; "+", Remove worktree) over its conversations.
 * Labels collapse their groups (server state). The list fades out above the footer: the
 * connection, `actions` (the shell's keyboard shortcuts and sidebar toggle) and Settings.
 */
export function Sidebar({ actions }: { actions?: ReactNode }) {
  const { loaded, branches, sidebar, liveCount, connection } = useLive(
    useShallow((s) => ({
      loaded: s.loaded,
      branches: s.branches,
      sidebar: s.sidebar,
      liveCount: Object.values(s.agents).filter(isLive).length,
      connection: s.connection,
    })),
  );
  const registry = useLiveRegistry();
  const currentId = useParams({ strict: false }).agentId;
  const [pickerOpen, setPickerOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<InboxFilter>("all");
  const compact = useUiPrefs((s) => s.density === "compact");
  const now = useNow(RELATIVE_TIME_TICK_MS);
  const folders = useSelectFolder();
  const conversation = useOpenConversation();
  const pendingKey = conversation.pending?.key;
  const start = useOpenAgent();
  const busy = folders.busy || start.isPending;
  const groups = useOverviewGroups();
  const list = useMemo(
    () =>
      buildSidebarList(groups, {
        filter,
        query,
        statusOf: (row) => agentStatus(row.agent, row.key === pendingKey),
      }),
    [groups, filter, query, pendingKey],
  );

  const setSidebar = (patch: SidebarPatch) => {
    registry.setSidebar(patch).catch((error: unknown) => {
      toast.error(errorMessage(error));
    });
  };
  const collapsed = new Set(sidebar.collapsed);
  const pinned = new Set(sidebar.pinned);
  /** Collapsed, unless a search or filter shows every group open (the stored state untouched). */
  const isCollapsed = (path: string) => !list.filtering && collapsed.has(path);
  const toggleOf = (path: string) =>
    list.filtering ? undefined : () => setSidebar({ collapsed: { [path]: !collapsed.has(path) } });

  const conversationItem = ({ row, status, folder: outside }: InboxRow, folder: string) => (
    <ConversationItem
      key={row.key}
      row={row}
      status={status}
      outside={outside}
      branches={branches}
      folder={folder}
      time={formatRelative(row.recency.at, now)}
      current={row.agent !== undefined && row.agent.id === currentId}
      compact={compact}
      busy={busy}
      onOpen={conversation.open}
    />
  );
  const items = (rows: readonly InboxRow[], folder: string) =>
    rows.map((item) => conversationItem(item, folder));
  /** A flat section of rows from any group (Needs you, Active), each labelled with its group. */
  const flatSection = (label: string, rows: readonly InboxRow[]) =>
    rows.length > 0 && (
      <section aria-label={label} className="mt-3 flex flex-col">
        <h2 className="flex min-h-8 items-center px-(--row-pad-x) pl-[calc(var(--row-pad-x)+28px)] text-meta font-semibold text-muted-foreground">
          {label}
        </h2>
        <ul className="flex flex-col pt-1">
          {rows.map((item) => conversationItem(item, item.folder ?? ""))}
        </ul>
      </section>
    );

  /** "+": a new conversation in `folder`, a spinner while it starts. */
  const newHere = (folder: SidebarFolder) => {
    const starting =
      start.isPending &&
      start.variables !== undefined &&
      "cwd" in start.variables &&
      start.variables.cwd === folder.cwd;
    return (
      <Button
        variant="ghost"
        size="icon-xs"
        disabled={busy}
        aria-label={`New conversation in ${folder.label}`}
        className={cn(!starting && revealed)}
        onClick={() => start.mutate({ cwd: folder.cwd })}
      >
        {starting ? <LoaderIcon className="animate-spin" /> : <PlusIcon />}
      </Button>
    );
  };
  /** A collapsed group's marks: its rows', the spinner while a request runs in one of `cwds`. */
  const marksOf = (cwds: readonly string[], rows: readonly SidebarRow[]) => {
    const marks = hiddenMarks(rows);
    return folders.pending !== undefined &&
      cwds.includes(folders.pending) &&
      !marks.includes("working")
      ? (["working", ...marks] as AgentStatusKind[])
      : marks;
  };
  /** A listed group's rows outside Needs you and Active, which its collapsed label stands for. */
  const listedRows = (shown: SidebarListGroup) =>
    [...shown.items, ...shown.worktrees.flatMap((worktree) => worktree.items)].map(
      (item) => item.row,
    );
  const holdsCurrent = (rows: readonly SidebarRow[]) =>
    rows.some((row) => row.agent !== undefined && row.agent.id === currentId);

  const folderItem = (
    group: Extract<SidebarGroup, { kind: "folder" }>,
    shown: SidebarListGroup,
  ) => {
    const shut = isCollapsed(group.cwd);
    const folder = plainFolder(group);
    return (
      <GroupSection
        key={`folder:${group.cwd}`}
        kind="folder"
        label={group.label}
        path={group.cwd}
        collapsed={shut}
        onToggle={group.missing ? undefined : toggleOf(group.cwd)}
        current={shut && holdsCurrent(listedRows(shown))}
        extras={
          <LabelExtras
            branch={liveBranch(branches, group.cwd, group.items)}
            missing={group.missing}
            marks={shut ? marksOf([group.cwd], listedRows(shown)) : []}
          />
        }
        actions={canStartIn(folder) && newHere(folder)}
      >
        {items(shown.items, group.label)}
      </GroupSection>
    );
  };

  const repoItem = (group: Extract<SidebarGroup, { kind: "repo" }>, shown: SidebarListGroup) => {
    const shut = isCollapsed(group.repo);
    const main = group.worktrees.find((worktree) => worktree.role === "main");
    // From the overview's group: a search or filter never changes the layout.
    const nested = nestsCheckouts(group);
    const mainFolder = main && checkoutFolder(group, main);
    const pin = (
      <Button
        variant="ghost"
        size="icon-xs"
        aria-label={`Pin ${group.label}`}
        aria-pressed={pinned.has(group.repo)}
        className={cn(!pinned.has(group.repo) && revealed)}
        onClick={() => setSidebar({ pinned: { [group.repo]: !pinned.has(group.repo) } })}
      >
        <PinIcon className={cn(pinned.has(group.repo) && "fill-current")} />
      </Button>
    );
    return (
      <GroupSection
        key={`repo:${group.repo}`}
        kind="repo"
        label={group.label}
        path={group.repo}
        collapsed={shut}
        onToggle={toggleOf(group.repo)}
        current={shut && holdsCurrent(listedRows(shown))}
        extras={
          <LabelExtras
            branch={!nested && main ? liveBranch(branches, main.cwd, main.items) : undefined}
            marks={
              shut
                ? marksOf([group.repo, ...group.worktrees.map(({ cwd }) => cwd)], listedRows(shown))
                : []
            }
          />
        }
        actions={
          <>
            {pin}
            <span className={revealed}>
              <NewWorktreeButton compact repo={{ path: group.repo, label: group.label }} />
            </span>
            {!nested && canStartIn(mainFolder) && newHere(mainFolder)}
          </>
        }
      >
        {items(shown.items, group.label)}
        {nested
          ? shown.worktrees.map(({ worktree, items: rows }) => {
              const folder = checkoutFolder(group, worktree);
              const name = checkoutLabel(group.label, worktree.label);
              return (
                <li key={worktree.cwd} className="flex flex-col">
                  <div
                    data-testid="sidebar-folder"
                    className="group/label flex min-w-0 items-center rounded-12 text-subtle-foreground hover:bg-chip"
                  >
                    <button
                      type="button"
                      disabled={folders.busy}
                      aria-current={
                        currentId === undefined && worktree.cwd === folders.current
                          ? "page"
                          : undefined
                      }
                      className={labelRow}
                      onClick={() => folders.select(folder)}
                    >
                      <span className="flex w-4 shrink-0 justify-center">
                        {folders.pending === worktree.cwd ? (
                          <StatusMark status="working" />
                        ) : (
                          <ListingGroupIcon kind="worktree" />
                        )}
                      </span>
                      <span
                        data-testid="sidebar-folder-label"
                        className="min-w-0 truncate"
                        title={worktree.cwd}
                      >
                        {worktree.label}
                      </span>
                      <LabelExtras
                        branch={liveBranch(branches, worktree.cwd, worktree.items)}
                        missing={worktree.missing}
                      />
                    </button>
                    <div className="flex shrink-0 items-center pr-1">
                      {canStartIn(folder) && newHere(folder)}
                      {worktree.role === "worktree" && (
                        <RemoveWorktreeButton
                          compact
                          target={{ path: worktree.cwd, label: worktree.label }}
                          name={name}
                          className={cn("transition-none", revealed)}
                        />
                      )}
                    </div>
                  </div>
                  {rows.length > 0 && <ul className="flex flex-col pl-3">{items(rows, name)}</ul>}
                </li>
              );
            })
          : items(
              shown.worktrees.find(({ worktree }) => worktree.role === "main")?.items ?? [],
              group.label,
            )}
      </GroupSection>
    );
  };

  return (
    <nav
      aria-label="Conversations"
      className="flex h-full min-h-0 flex-col pt-2 [--fs-row-meta:12px] [--fs-row-title:14px] [--row-pad-x:8px] [--row-pad-y:8px]"
    >
      <div className="titlebar flex h-15 shrink-0 items-center gap-3 pr-(--titlebar-pad-right) pl-(--titlebar-pad-left) [--titlebar-pad-left:0.5rem] [--titlebar-pad-right:1rem]">
        <SearchField value={query} onChange={setQuery} />
        <RoundButton
          quiet
          aria-label="New conversation"
          title="New conversation"
          onClick={() => setPickerOpen(true)}
        >
          <SquarePenIcon />
        </RoundButton>
      </div>
      {/* biome-ignore lint/a11y/useSemanticElements: a set of toggle buttons, not a form <fieldset> */}
      <div role="group" aria-label="Filter" className="flex shrink-0 gap-1 px-4 pb-2">
        {INBOX_FILTERS.map((value) => (
          <FilterChip
            key={value}
            filter={value}
            count={list.counts[value]}
            selected={filter === value}
            onSelect={() => setFilter(filter === value ? "all" : value)}
          />
        ))}
      </div>

      <div
        data-testid="sidebar-list"
        className="min-h-0 flex-1 overflow-y-auto px-2 pb-6 mask-[linear-gradient(to_bottom,#000_calc(100%-1.5rem),transparent)] [scrollbar-width:none]"
      >
        {!loaded && (
          <p className="flex items-center gap-2 p-3 text-sm text-muted-foreground">
            <LoaderIcon className="size-4 animate-spin" /> Loading…
          </p>
        )}
        {loaded && groups.length === 0 && (
          <p className="p-3 text-sm text-muted-foreground">No conversations yet.</p>
        )}
        {loaded &&
          groups.length > 0 &&
          list.filtering &&
          list.needs.length === 0 &&
          list.active.length === 0 &&
          list.groups.length === 0 && (
            <p className="p-3 text-sm text-muted-foreground">No matches.</p>
          )}
        {flatSection("Needs you", list.needs)}
        {flatSection("Active", list.active)}
        {list.groups.length > 0 && (
          <ul aria-label="Folders" className="flex flex-col">
            {list.groups.map((shown) =>
              shown.group.kind === "folder"
                ? folderItem(shown.group, shown)
                : repoItem(shown.group, shown),
            )}
          </ul>
        )}
      </div>

      <div className="box-content flex h-15 shrink-0 items-center gap-1 pr-3 pl-4 pb-2">
        <span className="flex w-4 shrink-0 justify-center">
          <ConnectionIndicator compact />
        </span>
        <div aria-hidden className="ml-2 min-w-0 flex-1">
          <b className="block truncate text-sm leading-5 font-medium">
            {CONNECTION_LABEL[connection]}
          </b>
          <span className="block truncate text-micro text-muted-foreground">
            {liveCount} {liveCount === 1 ? "agent" : "agents"} running
          </span>
        </div>
        {actions}
        <RoundButton quiet asChild>
          <Link to="/settings" aria-label="Settings" title="Settings">
            <SlidersHorizontalIcon />
          </Link>
        </RoundButton>
      </div>
      <ProjectPicker open={pickerOpen} onOpenChange={setPickerOpen} />
    </nav>
  );
}
