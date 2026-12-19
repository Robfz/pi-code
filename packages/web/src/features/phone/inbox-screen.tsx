import { Link } from "@tanstack/react-router";
import {
  ActivityIcon,
  ArrowUpIcon,
  CircleCheckIcon,
  FolderIcon,
  LayersIcon,
  type LucideIcon,
  MessageCircleMoreIcon,
  MoreHorizontalIcon,
  PinIcon,
  PlusIcon,
  SearchIcon,
  SettingsIcon,
  SquarePenIcon,
} from "lucide-react";
import { memo, useMemo, useState } from "react";
import { useShallow } from "zustand/react/shallow";
import {
  ConversationRowContent,
  conversationRowClass,
  rowDividerClass,
} from "@/components/conversation-row";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { WorkingDots } from "@/components/working-dots";
import { AgentsLoading } from "@/features/catalog/agents-loading";
import { ProjectPicker } from "@/features/catalog/project-picker";
import { useNewConversationPicker } from "@/features/catalog/use-new-conversation-picker";
import { composerShellClass, QUIET_ROUND } from "@/features/conversation/composer";
import { ConversationOpener, useOpenConversation } from "@/features/conversation/conversation-tabs";
import { checkoutLabel, type SidebarRow } from "@/features/sidebar/sidebar-model";
import { useOverviewGroups } from "@/features/sidebar/use-overview";
import { useWorktreeActions } from "@/features/worktrees/worktree-actions";
import { agentStatus } from "@/lib/agent-status";
import { formatRelative } from "@/lib/time";
import { RELATIVE_TIME_TICK_MS, useNow } from "@/lib/use-now";
import { cn } from "@/lib/utils";
import { useLive } from "@/store/context";
import { DockFade } from "./composer-dock";
import {
  buildInbox,
  FILTER_LABEL,
  INBOX_FILTERS,
  type InboxFilter,
  type InboxRow,
  type InboxSection,
  rowMeta,
} from "./inbox-model";
import { PhoneHeader, RoundButton } from "./phone-header";

/** Scrolled past this, the large title has gone under the header and the compact one shows. */
const TITLE_SCROLL_PX = 48;

const TILE_ICON: Record<InboxFilter, LucideIcon> = {
  all: LayersIcon,
  working: ActivityIcon,
  input: MessageCircleMoreIcon,
  done: CircleCheckIcon,
};

const TILE_DISC: Record<InboxFilter, string> = {
  all: "bg-chip text-subtle-foreground",
  working: "bg-brand-soft text-brand-text",
  input: "bg-status-input-soft text-status-input-text",
  done: "bg-status-done-soft text-status-done-text",
};

/**
 * A filter tile (mockup `.tile`): a tinted icon disc over the label, the count at the bottom
 * right. Selected, an accent-soft fill and a solid accent disc.
 */
function Tile({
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
  const Icon = TILE_ICON[filter];
  return (
    <button
      type="button"
      aria-pressed={selected}
      aria-label={`${FILTER_LABEL[filter]}, ${count}`}
      data-tone={filter}
      onClick={onSelect}
      className="grid h-24 grid-cols-[minmax(0,1fr)_auto] grid-rows-[32px_1fr_auto] items-baseline gap-x-2 rounded-24 bg-panel p-4 text-left outline-none transition-[background-color,transform] duration-(--t-fast) focus-visible:ring-2 focus-visible:ring-ring/50 active:scale-[0.97] aria-pressed:bg-[image:linear-gradient(var(--brand-soft),var(--brand-soft))]"
    >
      <span
        className={cn(
          "col-start-1 row-start-1 flex size-8 items-center justify-center self-start rounded-full transition-colors duration-(--t-fast)",
          selected ? "bg-brand text-brand-foreground" : TILE_DISC[filter],
        )}
      >
        <Icon aria-hidden className="size-(--ic-row)" />
      </span>
      <span
        className={cn(
          "col-start-1 row-start-3 truncate text-step font-medium",
          selected ? "text-foreground" : "text-subtle-foreground",
        )}
      >
        {FILTER_LABEL[filter]}
      </span>
      <span
        className={cn(
          "col-start-2 row-start-3 text-2xl leading-6 font-semibold tracking-tight tabular-nums",
          filter === "input" && "text-status-input-text",
        )}
      >
        {count}
      </span>
    </button>
  );
}

/** The meta line of a row: its status (amber or red) or branch, then its folder when elsewhere. */
function Meta({ item, branches }: { item: InboxRow; branches: Record<string, string> }) {
  const meta = rowMeta(item, branches);
  return (
    <>
      {meta.status && (
        <span
          className={cn(
            "font-medium",
            meta.status.tone === "input" ? "text-status-input-text" : "text-status-error-text",
          )}
        >
          {meta.status.text}
        </span>
      )}
      {meta.status && meta.rest !== "" && " · "}
      {meta.rest}
    </>
  );
}

/**
 * One inbox row, opening its conversation (`ConversationOpener`). Memoised: the minute tick
 * re-renders only the rows whose time changes.
 */
const InboxItem = memo(function InboxItem({
  item,
  branches,
  time,
  busy,
  onOpen,
}: {
  item: InboxRow;
  branches: Record<string, string>;
  time: string;
  busy: boolean;
  onOpen(row: SidebarRow): void;
}) {
  const { row, status } = item;
  const content = (
    <ConversationRowContent
      status={status}
      title={row.title}
      meta={<Meta item={item} branches={branches} />}
      at={row.recency.at}
      time={time}
    />
  );
  return (
    <li data-testid="inbox-row" className={rowDividerClass}>
      <ConversationOpener row={row} busy={busy} className={conversationRowClass} onOpen={onOpen}>
        {content}
      </ConversationOpener>
    </li>
  );
});

/** A repo section's worktree actions: New worktree, and Remove for each linked or missing one. */
function RepoActions({ section }: { section: InboxSection }) {
  const { openNewWorktree, requestRemove, removing } = useWorktreeActions();
  const group = section.group;
  if (group?.kind !== "repo") return null;
  const removable = group.worktrees.filter(
    (worktree) => worktree.role === "worktree" || worktree.missing,
  );
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        aria-label={`Worktree actions for ${group.label}`}
        className="relative -my-1 ml-auto flex size-7 shrink-0 items-center justify-center rounded-full text-muted-foreground outline-none after:absolute after:-inset-2 hover:bg-chip focus-visible:ring-2 focus-visible:ring-ring/50"
      >
        <MoreHorizontalIcon aria-hidden className="size-(--ic-row)" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-auto">
        <DropdownMenuItem
          onSelect={() => openNewWorktree({ path: group.repo, label: group.label })}
        >
          New worktree
        </DropdownMenuItem>
        {removable.map((worktree) => (
          <DropdownMenuItem
            key={worktree.cwd}
            variant="destructive"
            disabled={removing !== undefined}
            onSelect={() => requestRemove({ path: worktree.cwd, label: worktree.label })}
          >
            Remove worktree {checkoutLabel(group.label, worktree.label)}
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

const SECTION_ICON: Record<InboxSection["kind"], LucideIcon> = {
  needs: MessageCircleMoreIcon,
  pinned: PinIcon,
  group: FolderIcon,
};

function Section({
  section,
  branches,
  now,
  busy,
  onOpen,
}: {
  section: InboxSection;
  branches: Record<string, string>;
  now: number;
  /** A restart or resume runs: rows don't open. */
  busy: boolean;
  onOpen(row: SidebarRow): void;
}) {
  const Icon = SECTION_ICON[section.kind];
  const path = section.group?.kind === "folder" ? section.group.cwd : section.group?.repo;
  return (
    <section aria-label={section.label} className="flex flex-col">
      <h2 className="mx-4 mt-6 mb-2 flex min-h-5 items-center gap-3 px-(--row-pad-x) text-meta leading-5 font-semibold text-muted-foreground">
        <span className="flex w-4 shrink-0 justify-center text-faint-foreground">
          <Icon aria-hidden className="size-(--ic-meta)" />
        </span>
        <span className="min-w-0 truncate" title={path}>
          {section.label}
        </span>
        <RepoActions section={section} />
      </h2>
      <ul className="mx-4 overflow-hidden rounded-24 bg-panel">
        {section.rows.map((item) => (
          <InboxItem
            key={item.row.key}
            item={item}
            branches={branches}
            time={formatRelative(item.row.recency.at, now)}
            busy={busy}
            onOpen={onOpen}
          />
        ))}
      </ul>
    </section>
  );
}

/** "••• N working · N need you", the parts with a zero left out; nothing when both are. */
function Summary({ working, input }: { working: number; input: number }) {
  if (working === 0 && input === 0) return null;
  return (
    <p className="mt-1 flex items-center gap-2 text-meta text-muted-foreground">
      {working > 0 && (
        <>
          <WorkingDots />
          <span>{working} working</span>
        </>
      )}
      {working > 0 && input > 0 && <span className="-mx-1 text-faint-foreground">·</span>}
      {input > 0 && (
        <span className="text-status-input-text">
          {input} need{input === 1 ? "s" : ""} you
        </span>
      )}
    </p>
  );
}

/**
 * The phone's `/` (`docs/design/03-web-client.md`, "Inbox"; mockup screen A): Settings, Search
 * (`/sessions`) and New conversation in the header; the large title with what's working and what
 * needs the user; four filter tiles; the overview's conversations under Needs you and their
 * groups (`buildInbox`); a composer pill at the bottom that opens the new-conversation picker.
 * Scrolled past the large title, a compact one shows in the header.
 */
export function InboxScreen() {
  const [pickerOpen, setPickerOpen] = useNewConversationPicker();
  const groups = useOverviewGroups();
  const { loaded, branches, pinned } = useLive(
    useShallow((s) => ({ loaded: s.loaded, branches: s.branches, pinned: s.sidebar.pinned })),
  );
  const [filter, setFilter] = useState<InboxFilter>("all");
  const [scrolled, setScrolled] = useState(false);
  const conversation = useOpenConversation();
  const pendingKey = conversation.pending?.key;
  const now = useNow(RELATIVE_TIME_TICK_MS);
  const inbox = useMemo(
    () =>
      buildInbox(groups, {
        pinned,
        filter,
        statusOf: (row) => agentStatus(row.agent, row.key === pendingKey),
      }),
    [groups, pinned, filter, pendingKey],
  );
  const openPicker = () => setPickerOpen(true);

  return (
    <div className="dock-space relative flex h-dvh flex-col overflow-clip bg-canvas-page">
      <PhoneHeader
        className={cn(
          "transition-[background-color] duration-200",
          scrolled && "bg-canvas/90 backdrop-blur-md",
        )}
      >
        <RoundButton asChild>
          <Link to="/settings" aria-label="Settings">
            <SettingsIcon />
          </Link>
        </RoundButton>
        <span
          aria-hidden
          data-testid="compact-title"
          className={cn(
            "pointer-events-none absolute left-[calc(1rem+var(--btn)+0.75rem)] text-[17px] leading-5 font-semibold transition-[opacity,translate] duration-200 ease-standard",
            scrolled ? "opacity-100" : "translate-y-1 opacity-0",
          )}
        >
          Inbox
        </span>
        <span className="flex-1" />
        <RoundButton asChild>
          <Link to="/sessions" aria-label="Search">
            <SearchIcon />
          </Link>
        </RoundButton>
        <RoundButton aria-label="New conversation" onClick={openPicker}>
          <SquarePenIcon />
        </RoundButton>
      </PhoneHeader>
      <div
        data-testid="inbox-scroll"
        onScroll={(event) => setScrolled(event.currentTarget.scrollTop > TITLE_SCROLL_PX)}
        className={cn(
          "min-h-0 flex-1 overflow-x-hidden overflow-y-auto overscroll-contain [scrollbar-width:none]",
          scrolled && "mask-[linear-gradient(transparent,#000_1rem)]",
        )}
      >
        <div className="pt-2 pb-(--dock-space)">
          <div className="px-4">
            <h1 className="text-[30px] leading-9 font-semibold tracking-[-0.015em]">Inbox</h1>
            <Summary working={inbox.counts.working} input={inbox.counts.input} />
          </div>
          <div className="mx-4 mt-6 grid grid-cols-2 gap-3">
            {INBOX_FILTERS.map((value) => (
              <Tile
                key={value}
                filter={value}
                count={inbox.counts[value]}
                selected={filter === value}
                onSelect={() => setFilter(filter === value ? "all" : value)}
              />
            ))}
          </div>
          {!loaded && (
            <div className="mx-4 mt-6 px-4">
              <AgentsLoading />
            </div>
          )}
          {loaded && inbox.sections.length === 0 && (
            <p className="mx-4 mt-6 px-4 text-sm text-muted-foreground">
              {inbox.counts.all === 0
                ? "No conversations yet. Start one, or search older sessions."
                : `Nothing under ${FILTER_LABEL[filter]}.`}
            </p>
          )}
          {inbox.sections.map((section) => (
            <Section
              key={section.key}
              section={section}
              branches={branches}
              now={now}
              busy={pendingKey !== undefined}
              onOpen={conversation.open}
            />
          ))}
        </div>
      </div>
      <DockFade to="var(--canvas)" />
      <div className="absolute inset-x-4 bottom-(--dock-bottom) z-20">
        <button
          type="button"
          onClick={openPicker}
          className={cn(
            composerShellClass("pill"),
            "w-full text-left outline-none focus-visible:ring-2 focus-visible:ring-ring/50",
          )}
        >
          <span aria-hidden className={cn(QUIET_ROUND, "inline-flex items-center justify-center")}>
            <PlusIcon />
          </span>
          <span className="min-w-0 flex-1 truncate px-1 text-prose text-muted-foreground">
            Ask pi to build…
          </span>
          <span aria-hidden className={cn(QUIET_ROUND, "inline-flex items-center justify-center")}>
            <ArrowUpIcon strokeWidth={2.25} />
          </span>
        </button>
      </div>
      <ProjectPicker open={pickerOpen} onOpenChange={setPickerOpen} />
    </div>
  );
}
