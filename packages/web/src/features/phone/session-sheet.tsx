import { useNavigate } from "@tanstack/react-router";
import {
  ChevronRightIcon,
  EllipsisVerticalIcon,
  GaugeIcon,
  GitBranchIcon,
  GitCompareIcon,
  GitForkIcon,
  ListTreeIcon,
  type LucideIcon,
  PencilLineIcon,
  ShrinkIcon,
  SlidersHorizontalIcon,
  SquarePenIcon,
  Trash2Icon,
} from "lucide-react";
import { type ReactNode, useState } from "react";
import { StatusDot } from "@/components/agent-status";
import { Sheet, SheetContent, SheetDescription, SheetTitle } from "@/components/ui/sheet";
import { WorkingDots } from "@/components/working-dots";
import { useOpenAgent } from "@/features/catalog/use-open-agent";
import { type ActionSheet, useConversationUi } from "@/features/conversation/conversation-ui";
import { StatusChips } from "@/features/conversation/extension-ui";
import { contextTone, UncommittedDot } from "@/features/conversation/status-bar";
import {
  useConversationAgent,
  useConversationTitle,
} from "@/features/conversation/use-conversation-agent";
import { useStopRun } from "@/features/conversation/use-stop-run";
import { useReviewStore } from "@/features/review/review-state";
import { useDeleteConversation } from "@/features/sessions/delete-conversation";
import { ConnectionIndicator } from "@/features/sidebar/connection-indicator";
import { canStartIn } from "@/features/sidebar/sidebar-model";
import { useFolder } from "@/features/sidebar/use-overview";
import { agentStatus, STATUS_LABEL } from "@/lib/agent-status";
import { formatCost, formatSeconds, formatTokens } from "@/lib/time";
import { useElapsed } from "@/lib/use-elapsed";
import { cn } from "@/lib/utils";
import { useConversation } from "@/store/context";
import { selectIsRunning, selectSubagentSpend, selectWorking } from "@/store/selectors";
import { phoneScrimClass, phoneSheetClass, SheetGrabber } from "./bottom-sheet";
import { RoundButton } from "./phone-header";
import { useConversationPlace } from "./use-conversation-place";
import { useSheetBack } from "./use-sheet-back";

/** A read-only fact (mockup `.sheet-head p`): its glyph in the lead column, 13px muted text. */
function InfoLine({ lead, children }: { lead: ReactNode; children: ReactNode }) {
  return (
    <p className="mt-1 flex min-w-0 items-center gap-2 px-4 text-meta whitespace-nowrap text-muted-foreground">
      <span className="mr-1 flex w-4 shrink-0 justify-center text-faint-foreground">{lead}</span>
      {children}
    </p>
  );
}

const Sep = () => <span className="-mx-1 text-faint-foreground">·</span>;

/** The context meter (mockup `.mini-bar`), in the status bar's tones (`contextTone`). */
function ContextMeter({ percent }: { percent: number }) {
  return (
    <span
      data-testid="context-bar"
      className="h-1 w-10 shrink-0 overflow-hidden rounded-full bg-input"
    >
      <span
        className={cn("block h-full rounded-full", contextTone(percent))}
        style={{ width: `${Math.min(100, Math.max(0, percent))}%` }}
      />
    </span>
  );
}

/**
 * An action row (mockup `.act`): 48px, its icon in the lead column, › when it goes to another
 * page; `danger` in the error text colour.
 */
function Action({
  icon: Icon,
  lead,
  label,
  navigates = false,
  danger = false,
  disabled = false,
  onSelect,
}: {
  icon?: LucideIcon;
  lead?: ReactNode;
  label: string;
  navigates?: boolean;
  danger?: boolean;
  disabled?: boolean;
  onSelect(): void;
}) {
  return (
    <li className="relative not-first:before:absolute not-first:before:top-0 not-first:before:right-4 not-first:before:left-11 not-first:before:h-px not-first:before:bg-border">
      <button
        type="button"
        disabled={disabled}
        onClick={onSelect}
        className={cn(
          "flex h-12 w-full items-center gap-3 px-4 text-left text-[length:var(--fs-body)] leading-5 outline-none active:bg-chip focus-visible:bg-chip disabled:opacity-50",
          danger && "text-status-error-text",
        )}
      >
        <span
          className={cn(
            "flex w-4 shrink-0 justify-center",
            danger ? "text-status-error-text" : "text-muted-foreground",
          )}
        >
          {Icon ? <Icon aria-hidden className="size-(--ic-row)" /> : lead}
        </span>
        <span className="min-w-0 flex-1 truncate">{label}</span>
        {navigates && (
          <ChevronRightIcon aria-hidden className="size-(--ic-row) text-faint-foreground" />
        )}
      </button>
    </li>
  );
}

function ActionCard({ children }: { children: ReactNode }) {
  return <ul className="mx-4 flex flex-col overflow-hidden rounded-16 bg-chip">{children}</ul>;
}

/**
 * The phone conversation's ⋮ sheet (`docs/design/03-web-client.md`, "Session sheet"; mockup
 * screen D): the title and run state, folder and branch, the context meter and cost (opening the
 * stats sheet), the connection and extension status chips; then Review changes, Session tree,
 * Fork, Rename, Compact, New conversation in this folder, Settings and Delete, and Stop run while
 * the run is active. System back closes it, and a page it opens takes its history entry, or pops
 * it when it's this page (`useSheetBack`).
 */
export function SessionSheet({
  open,
  onOpenChange,
}: {
  open: boolean;
  onOpenChange(open: boolean): void;
}) {
  const close = () => onOpenChange(false);
  useSheetBack(open, close);
  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent
        side="bottom"
        data-testid="session-sheet"
        showCloseButton={false}
        overlayClassName={phoneScrimClass}
        className={cn(phoneSheetClass, "overflow-y-auto [scrollbar-width:none]")}
      >
        <SessionSheetBody close={close} />
      </SheetContent>
    </Sheet>
  );
}

/** The sheet's content, mounted only while it shows, so a closed sheet follows no state. */
function SessionSheetBody({ close }: { close(): void }) {
  const navigate = useNavigate();
  const agentId = useConversation((s) => s.agentId);
  const conversation = useConversationAgent();
  const { agent } = conversation;
  const title = useConversationTitle(conversation.session);
  const place = useConversationPlace(conversation);
  const working = useConversation(selectWorking);
  const running = useConversation(selectIsRunning);
  const elapsed = useElapsed(useConversation((s) => (working ? s.live.run.startedAt : undefined)));
  const dirty = useConversation((s) => s.gitStatus?.dirty === true);
  const usage = useConversation((s) => s.stats?.contextUsage);
  const cost = useConversation((s) => s.stats?.cost);
  const subagentSpend = useConversation(selectSubagentSpend);
  const ready = useConversation((s) => s.hydrated && s.agent.status === "ready");
  const folder = useFolder(agent.cwd);
  const openSheet = useConversationUi((s) => s.openSheet);
  const start = useOpenAgent();
  const { confirm } = useDeleteConversation();
  const { stop } = useStopRun();
  const status = working ? "working" : agentStatus(agent);

  const action = (kind: ActionSheet) => () => {
    close();
    openSheet(agentId, kind);
  };
  const go = (to: "/agents/$agentId/diff" | "/agents/$agentId/tree") => () => {
    void navigate({ to, params: { agentId } });
  };

  return (
    <>
      <SheetGrabber />
      <div className="px-4 pb-4">
        <SheetTitle className="text-xl leading-7 font-semibold break-words">{title}</SheetTitle>
        <SheetDescription className="sr-only">Session details and actions</SheetDescription>
        <InfoLine lead={working ? <WorkingDots /> : <StatusDot status={status} />}>
          <span>{STATUS_LABEL[status]}</span>
          {elapsed !== undefined && (
            <>
              <Sep />
              <span className="tabular-nums">{formatSeconds(elapsed)}</span>
            </>
          )}
          <span className="ml-auto">
            <ConnectionIndicator />
          </span>
        </InfoLine>
        {place.repo !== undefined && (
          <InfoLine lead={<GitBranchIcon aria-hidden className="size-(--ic-meta)" />}>
            <span className="min-w-0 truncate">
              {place.repo}
              {place.branch !== undefined && ` · ${place.branch}`}
            </span>
            {dirty && <UncommittedDot />}
          </InfoLine>
        )}
        <button
          type="button"
          aria-label="Session stats"
          disabled={!ready}
          onClick={action("stats")}
          className="block w-full rounded-8 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring/50 active:bg-chip"
        >
          <InfoLine lead={<GaugeIcon aria-hidden className="size-(--ic-meta)" />}>
            {usage === undefined ? (
              <span>Context unknown</span>
            ) : (
              <>
                <span className="tabular-nums">
                  {usage.percent === null ? "?" : `${Math.round(usage.percent)}%`} of{" "}
                  {formatTokens(usage.contextWindow)}
                </span>
                {usage.percent !== null && <ContextMeter percent={usage.percent} />}
              </>
            )}
            {cost !== undefined && (
              <>
                <Sep />
                <span className="tabular-nums">
                  {formatCost(cost)}
                  {subagentSpend !== undefined && ` (sa ${formatCost(subagentSpend)})`}
                </span>
              </>
            )}
          </InfoLine>
        </button>
        <div className="mt-2 px-4 empty:hidden">
          <StatusChips />
        </div>
      </div>
      <ActionCard>
        <Action
          icon={GitCompareIcon}
          label="Review changes"
          navigates
          onSelect={() => {
            useReviewStore.getState().setTab(agentId, "changes");
            go("/agents/$agentId/diff")();
          }}
        />
        <Action
          icon={ListTreeIcon}
          label="Session tree"
          navigates
          onSelect={go("/agents/$agentId/tree")}
        />
        <Action icon={GitForkIcon} label="Fork" disabled={!ready} onSelect={action("fork")} />
        <Action
          icon={PencilLineIcon}
          label="Rename"
          disabled={!ready}
          onSelect={action("rename")}
        />
        <Action icon={ShrinkIcon} label="Compact" disabled={!ready} onSelect={action("compact")} />
        <Action
          icon={SquarePenIcon}
          label="New conversation in this folder"
          disabled={!canStartIn(folder) || start.isPending}
          onSelect={() => {
            close();
            if (folder) start.mutate({ cwd: folder.cwd });
          }}
        />
        <Action
          icon={SlidersHorizontalIcon}
          label="Settings"
          navigates
          onSelect={() => void navigate({ to: "/settings" })}
        />
        <Action
          icon={Trash2Icon}
          label="Delete conversation"
          danger
          onSelect={() => {
            close();
            confirm({ agent }, title);
          }}
        />
      </ActionCard>
      {running && (
        <div className="mt-3">
          <ActionCard>
            <Action
              lead={<span aria-hidden className="size-3 rounded-xs bg-current" />}
              label="Stop run"
              danger
              onSelect={() => {
                close();
                void stop();
              }}
            />
          </ActionCard>
        </div>
      )}
    </>
  );
}

/**
 * A page's session menu: its ⋮ (`button`) and the session sheet (`sheet`), which `open` also
 * opens, e.g. from the title.
 */
export function useSessionMenu(): { open(): void; button: ReactNode; sheet: ReactNode } {
  const [isOpen, setOpen] = useState(false);
  return {
    open: () => setOpen(true),
    button: (
      <RoundButton aria-label="Session menu" onClick={() => setOpen(true)}>
        <EllipsisVerticalIcon />
      </RoundButton>
    ),
    sheet: <SessionSheet open={isOpen} onOpenChange={setOpen} />,
  };
}
