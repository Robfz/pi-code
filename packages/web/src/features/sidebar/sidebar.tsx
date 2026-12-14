import type { AgentInfo, SidebarPatch } from "@pi-code/protocol";
import { Link, useParams } from "@tanstack/react-router";
import {
  ActivityIcon,
  ChevronRightIcon,
  FolderPlusIcon,
  GitBranchIcon,
  LoaderIcon,
  PinIcon,
  SettingsIcon,
} from "lucide-react";
import { memo, type ReactNode, useCallback, useId, useMemo, useState } from "react";
import { toast } from "sonner";
import { useShallow } from "zustand/react/shallow";
import { StatusMark } from "@/components/agent-status";
import { Button } from "@/components/ui/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { ProjectPicker } from "@/features/catalog/project-picker";
import {
  ListingGroupIcon,
  type ListingGroupKind,
  MissingMark,
  NewWorktreeButton,
  RemoveWorktreeButton,
  worktreeSubgroupGuideClass,
} from "@/features/worktrees/worktree-actions";
import { type AgentStatusKind, agentStatus } from "@/lib/agent-status";
import { errorMessage } from "@/lib/api";
import { formatRelative } from "@/lib/time";
import { RELATIVE_TIME_TICK_MS, useNow } from "@/lib/use-now";
import { cn } from "@/lib/utils";
import { useLive, useLiveRegistry } from "@/store/context";
import { ConnectionIndicator } from "./connection-indicator";
import { useSelectFolder } from "./select-folder";
import {
  activeRows,
  allRows,
  checkoutFolder,
  checkoutLabel,
  containerFolder,
  hiddenMarks,
  liveBranch,
  plainFolder,
  type SidebarFolder,
  type SidebarGroup,
} from "./sidebar-model";
import { useOverviewGroups } from "./use-overview";

const rowClass =
  "flex min-w-0 flex-1 items-center gap-2 rounded-md h-7 pr-1 pl-2 text-left text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring/50 disabled:opacity-70";

const itemClass = (current: boolean) =>
  cn(
    "group/row relative flex min-w-0 items-center rounded-md text-subtle-foreground hover:bg-accent hover:text-foreground",
    current && "bg-sidebar-accent text-foreground hover:bg-sidebar-accent",
  );

/**
 * One Active row: a link to the live agent. Memoised on value props: an agent frame, a catalog
 * frame or the minute tick re-renders only the rows they change.
 */
const ActiveItem = memo(function ActiveItem({
  agent,
  title,
  pr,
  project,
  at,
  time,
  current,
  onSelect,
}: {
  agent: AgentInfo;
  title: string;
  /** The number of the PR the conversation is attached to. */
  pr: number | undefined;
  /** The folder's label. */
  project: string;
  /** The row's recency (epoch ms). */
  at: number;
  /** `at` as shown ("2m ago"). */
  time: string;
  current: boolean;
  onSelect(): void;
}) {
  return (
    <li data-testid="sidebar-row" className={itemClass(current)}>
      <Link
        to="/agents/$agentId"
        params={{ agentId: agent.id }}
        aria-current={current ? "page" : undefined}
        className={rowClass}
        onClick={onSelect}
      >
        <span className="flex size-4 shrink-0 items-center justify-center">
          <StatusMark status={agentStatus(agent)} />
        </span>
        <span data-testid="sidebar-row-title" className="min-w-0 flex-auto truncate">
          {title}
        </span>
        {pr !== undefined && (
          <span
            data-testid="sidebar-row-pr"
            title={`Attached to PR #${pr}`}
            className="shrink-0 font-mono text-xs text-muted-foreground"
          >
            #{pr}
          </span>
        )}
        {/* Title and label both start at their text's width; the label shrinks first (4×), down
            to a few characters, so the title keeps the room. */}
        <span
          className="max-w-[30%] min-w-10 shrink-[4] truncate text-xs text-muted-foreground"
          title={project}
        >
          {project}
        </span>
        <time
          dateTime={new Date(at).toISOString()}
          className="min-w-6 shrink-0 text-right text-xs text-muted-foreground"
        >
          {time}
        </time>
      </Link>
    </li>
  );
});

/** A folder row's label, branch, missing mark and aggregate marks. */
function FolderTitle({
  kind,
  label,
  path,
  branch,
  missing = false,
  marks,
  strong = false,
}: {
  kind: ListingGroupKind;
  label: string;
  /** Shown as the label's tooltip. */
  path: string;
  branch?: string | undefined;
  missing?: boolean | undefined;
  marks: readonly AgentStatusKind[];
  /** A repo's label, set in medium weight. */
  strong?: boolean;
}) {
  return (
    <>
      <ListingGroupIcon kind={kind} />
      <span
        data-testid="sidebar-folder-label"
        className={cn("min-w-0 truncate", strong && "font-medium text-foreground/80")}
        title={path}
      >
        {label}
      </span>
      {/* The branch gives way first; the label truncates only once the branch is gone. */}
      {branch !== undefined && (
        <span
          className="flex min-w-0 shrink-1000 items-center gap-0.5 overflow-hidden text-xs text-muted-foreground"
          title="Branch"
        >
          <GitBranchIcon aria-hidden className="size-3 shrink-0" />
          <span className="truncate font-mono">{branch}</span>
        </span>
      )}
      {missing && (
        <span className="text-xs text-muted-foreground">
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

/** A selectable folder row (folder, main checkout, worktree, or a repo's single row). */
function FolderRow({
  title,
  current,
  disabled,
  onSelect,
  actions,
}: {
  title: ReactNode;
  current: boolean;
  disabled: boolean;
  onSelect(): void;
  actions?: ReactNode;
}) {
  return (
    <li data-testid="sidebar-folder" className={itemClass(current)}>
      <button
        type="button"
        disabled={disabled}
        aria-current={current ? "page" : undefined}
        className={rowClass}
        onClick={onSelect}
      >
        {title}
      </button>
      {actions && <div className="flex shrink-0 items-center pr-1">{actions}</div>}
    </li>
  );
}

/**
 * A repo with linked worktrees or legacy container conversations: a collapsible header over its
 * checkouts' rows. With legacy conversations (`select`) its title selects the container and the
 * chevron alone toggles; otherwise the title toggles.
 */
function RepoHeader({
  label,
  collapsed,
  onToggle,
  title,
  current,
  select,
  disabled,
  actions,
  children,
}: {
  label: string;
  collapsed: boolean;
  onToggle(): void;
  title: ReactNode;
  current: boolean;
  /** Selects the container; set while it holds conversations. */
  select?: (() => void) | undefined;
  disabled: boolean;
  actions: ReactNode;
  children: ReactNode;
}) {
  const chevron = (
    <ChevronRightIcon
      aria-hidden
      className={cn(
        "size-[13px] shrink-0 text-faint-foreground transition-[opacity,transform] duration-150 group-data-[state=open]/header:rotate-90",
        // Shown while collapsed, and on hover or focus while open.
        !collapsed &&
          "opacity-0 group-hover/row:opacity-100 group-focus-visible/header:opacity-100 group-has-focus-visible/row:opacity-100",
      )}
    />
  );
  return (
    <Collapsible open={!collapsed} onOpenChange={onToggle} asChild>
      <li data-testid="sidebar-repo" className="flex flex-col gap-0.5">
        <div data-testid="sidebar-folder" className={itemClass(current)}>
          {select ? (
            <>
              <button
                type="button"
                disabled={disabled}
                aria-current={current ? "page" : undefined}
                className={rowClass}
                onClick={select}
              >
                {title}
              </button>
              <CollapsibleTrigger
                aria-label={`Toggle ${label}`}
                className="group/header flex size-6 shrink-0 cursor-pointer items-center justify-center rounded-sm outline-none focus-visible:ring-2 focus-visible:ring-ring/50"
              >
                {chevron}
              </CollapsibleTrigger>
            </>
          ) : (
            <CollapsibleTrigger
              aria-current={current ? "page" : undefined}
              className={cn(rowClass, "group/header cursor-pointer")}
            >
              {title}
              {chevron}
            </CollapsibleTrigger>
          )}
          <div className="flex shrink-0 items-center pr-1">{actions}</div>
        </div>
        {/* The 2px bleed keeps the rows' focus rings clear of the clip the animation needs. */}
        <CollapsibleContent className="-m-0.5 overflow-hidden p-0.5 duration-150 data-[state=closed]:animate-collapsible-up data-[state=open]:animate-collapsible-down">
          <ul className={cn(worktreeSubgroupGuideClass, "gap-0.5")}>{children}</ul>
        </CollapsibleContent>
      </li>
    </Collapsible>
  );
}

/**
 * Every live agent under Active (`activeRows`), links without a `×`; then the folder tree of
 * `overviewGroups`, rows with no conversations under them: a folder group is one row; a repo
 * with linked worktrees or legacy container conversations a collapsible header over its main
 * checkout's and linked worktrees' rows; any other repo one row opening its main checkout.
 * Selecting a row opens its folder's latest-active conversation (`useSelectFolder`). Rows show
 * the aggregate marks of their conversations (`hiddenMarks`); repo rows carry Pin and New
 * worktree, linked worktrees Remove worktree. Open folder (the project picker) sits between the
 * Active list and the folders; a footer holds the connection and Settings. `action` fills the titlebar row: the shell's toggle and its
 * keyboard shortcuts button, or the sheet's close; `onSelect` runs whenever a row, an Active row,
 * a picked folder or Settings is picked. Docked (`data-region="side"`), the titlebar row takes
 * the sidebar's chrome (`--chrome-sidebar`), the sidebar's own surface: under Window Controls
 * Overlay the traffic lights sit on it, on `theme-color` (`--surface-chrome`, the sidebar's).
 */
export function Sidebar({ action, onSelect }: { action?: ReactNode; onSelect?: () => void }) {
  const { loaded, branches, sidebar, prs } = useLive(
    useShallow((s) => ({
      loaded: s.loaded,
      branches: s.branches,
      sidebar: s.sidebar,
      prs: s.prs,
    })),
  );
  const registry = useLiveRegistry();
  const currentId = useParams({ strict: false }).agentId;
  const [pickerOpen, setPickerOpen] = useState(false);
  const now = useNow(RELATIVE_TIME_TICK_MS);
  const folders = useSelectFolder();
  const picked = useCallback(() => onSelect?.(), [onSelect]);

  const groups = useOverviewGroups();
  const active = useMemo(() => activeRows(groups), [groups]);
  const activeLabelId = useId();

  const setSidebar = (patch: SidebarPatch) => {
    registry.setSidebar(patch).catch((error: unknown) => {
      toast.error(errorMessage(error));
    });
  };
  const collapsed = new Set(sidebar.collapsed);
  const pinned = new Set(sidebar.pinned);

  /**
   * The row's marks: its conversations', the Working spinner while a request runs in one of its
   * folders (`cwds`).
   */
  const marksOf = (cwds: readonly string[], rows: SidebarFolder["rows"]) => {
    const marks = hiddenMarks(rows);
    return folders.pending !== undefined &&
      cwds.includes(folders.pending) &&
      !marks.includes("working")
      ? (["working", ...marks] as AgentStatusKind[])
      : marks;
  };
  const selectFolder = (folder: SidebarFolder) => () => {
    folders.select(folder);
    picked();
  };

  /** Pins or unpins a repo; filled while pinned. */
  const pin = (repo: string, name: string) => (
    <Button
      variant="ghost"
      size="icon-xs"
      aria-label={`Pin ${name}`}
      aria-pressed={pinned.has(repo)}
      onClick={() => setSidebar({ pinned: { [repo]: !pinned.has(repo) } })}
    >
      <PinIcon className={cn(pinned.has(repo) && "fill-current")} />
    </Button>
  );
  const repoActions = (group: Extract<SidebarGroup, { kind: "repo" }>) => (
    <>
      {pin(group.repo, group.label)}
      <NewWorktreeButton
        compact
        repo={{ path: group.repo, label: group.label }}
        onOpened={picked}
      />
    </>
  );

  const repoItem = (group: Extract<SidebarGroup, { kind: "repo" }>) => {
    const main = group.worktrees.find((worktree) => worktree.role === "main");
    const legacy = group.items.length > 0;
    if (!legacy && !group.worktrees.some((worktree) => worktree.role === "worktree")) {
      // One row: the repo's label, opening its main checkout.
      return (
        <FolderRow
          key={`repo:${group.repo}`}
          title={
            <FolderTitle
              kind="repo"
              strong
              label={group.label}
              path={group.repo}
              branch={main && liveBranch(branches, main.cwd, main.items)}
              marks={marksOf(main ? [main.cwd] : [], allRows(group))}
            />
          }
          current={main !== undefined && main.cwd === folders.current}
          disabled={folders.busy || main === undefined}
          onSelect={main ? selectFolder(checkoutFolder(group, main)) : picked}
          actions={repoActions(group)}
        />
      );
    }
    const isCollapsed = collapsed.has(group.repo);
    const holdsCurrent =
      group.repo === folders.current ||
      group.worktrees.some((worktree) => worktree.cwd === folders.current);
    return (
      <RepoHeader
        key={`repo:${group.repo}`}
        label={group.label}
        collapsed={isCollapsed}
        onToggle={() => setSidebar({ collapsed: { [group.repo]: !isCollapsed } })}
        title={
          <FolderTitle
            kind="repo"
            strong
            label={group.label}
            path={group.repo}
            marks={
              isCollapsed
                ? marksOf([group.repo, ...group.worktrees.map(({ cwd }) => cwd)], allRows(group))
                : marksOf(legacy ? [group.repo] : [], group.items)
            }
          />
        }
        current={(legacy && group.repo === folders.current) || (isCollapsed && holdsCurrent)}
        select={legacy ? selectFolder(containerFolder(group)) : undefined}
        disabled={folders.busy}
        actions={repoActions(group)}
      >
        {group.worktrees.map((worktree) => {
          const name = checkoutLabel(group.label, worktree.label);
          return (
            <FolderRow
              key={worktree.cwd}
              title={
                <FolderTitle
                  kind="worktree"
                  label={worktree.label}
                  path={worktree.cwd}
                  branch={liveBranch(branches, worktree.cwd, worktree.items)}
                  missing={worktree.missing}
                  marks={marksOf([worktree.cwd], worktree.items)}
                />
              }
              current={worktree.cwd === folders.current}
              disabled={folders.busy}
              onSelect={selectFolder(checkoutFolder(group, worktree))}
              actions={
                worktree.role === "worktree" && (
                  <RemoveWorktreeButton
                    compact
                    target={{ path: worktree.cwd, label: worktree.label }}
                    name={name}
                    className="transition-none pointer-fine:not-group-hover/row:not-group-has-focus-visible/row:opacity-0"
                  />
                )
              }
            />
          );
        })}
      </RepoHeader>
    );
  };

  return (
    <nav aria-label="Conversations" className="flex h-full min-h-0 flex-col">
      <div className="titlebar flex h-10 shrink-0 items-center gap-1 px-4 [--titlebar-pad:1rem] in-data-[region=side]:bg-chrome-sidebar">
        {action}
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto px-3 pb-4 [scrollbar-gutter:stable]">
        {!loaded && (
          <p className="flex items-center gap-2 p-3 text-sm text-muted-foreground">
            <LoaderIcon className="size-4 animate-spin" /> Loading…
          </p>
        )}
        {loaded && groups.length === 0 && (
          <p className="p-3 text-sm text-muted-foreground">No conversations yet.</p>
        )}
        {active.length > 0 && (
          // biome-ignore lint/a11y/useSemanticElements: a list of rows, not a form <fieldset>
          <div role="group" aria-labelledby={activeLabelId} className="flex flex-col gap-0.5">
            <div className="pt-3 pr-1 pb-0.5 pl-2 text-xs text-muted-foreground">
              <h2 className="flex min-h-6 items-center gap-2">
                <ActivityIcon aria-hidden className="size-3.5 shrink-0" />
                <span id={activeLabelId} className="font-medium text-foreground/80">
                  Active
                </span>
              </h2>
            </div>
            <ul className="flex flex-col gap-0.5">
              {active.map((row) => {
                const file = row.agent.sessionFile;
                return (
                  <ActiveItem
                    key={row.key}
                    agent={row.agent}
                    title={row.title}
                    pr={file === undefined ? undefined : prs[file]?.number}
                    project={row.project}
                    at={row.recency.at}
                    time={formatRelative(row.recency.at, now)}
                    current={row.agent.id === currentId}
                    onSelect={picked}
                  />
                );
              })}
            </ul>
          </div>
        )}
        {loaded && (
          <button
            type="button"
            className={cn(
              rowClass,
              "mt-5 w-full text-subtle-foreground hover:bg-accent hover:text-foreground",
            )}
            onClick={() => setPickerOpen(true)}
          >
            <FolderPlusIcon aria-hidden className="size-3.5 shrink-0 text-muted-foreground" />
            Open folder
          </button>
        )}
        {groups.length > 0 && (
          <ul aria-label="Folders" className="flex flex-col gap-0.5 pt-5">
            {groups.map((group) =>
              group.kind === "folder" ? (
                <FolderRow
                  key={`folder:${group.cwd}`}
                  title={
                    <FolderTitle
                      kind="folder"
                      label={group.label}
                      path={group.cwd}
                      branch={liveBranch(branches, group.cwd, group.items)}
                      missing={group.missing}
                      marks={marksOf([group.cwd], group.items)}
                    />
                  }
                  current={group.cwd === folders.current}
                  disabled={folders.busy}
                  onSelect={selectFolder(plainFolder(group))}
                />
              ) : (
                repoItem(group)
              ),
            )}
          </ul>
        )}
      </div>

      <div className="box-content flex h-10 shrink-0 items-center gap-1 px-4 pb-[env(safe-area-inset-bottom)]">
        <ConnectionIndicator />
        <Button variant="ghost" size="icon" className="ml-auto" asChild>
          <Link to="/settings" aria-label="Settings" title="Settings" onClick={picked}>
            <SettingsIcon />
          </Link>
        </Button>
      </div>
      <ProjectPicker
        open={pickerOpen}
        onOpenChange={setPickerOpen}
        title="Open folder"
        onOpened={picked}
      />
    </nav>
  );
}
