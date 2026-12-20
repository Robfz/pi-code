import { ChevronRightIcon, EllipsisVerticalIcon, GaugeIcon, GitBranchIcon } from "lucide-react";
import { type ReactNode, useState } from "react";
import { StatusDot } from "@/components/agent-status";
import { DotSep as Sep } from "@/components/dot-sep";
import { RoundButton } from "@/components/round-button";
import { Sheet, SheetContent, SheetDescription, SheetTitle } from "@/components/ui/sheet";
import { WorkingDots } from "@/components/working-dots";
import { ContextMeter, UncommittedDot } from "@/features/conversation/context-meter";
import { useConversationUi } from "@/features/conversation/conversation-ui";
import { StatusChips } from "@/features/conversation/extension-ui";
import {
  type SessionMenuItem,
  useSessionMenuItems,
} from "@/features/conversation/session-menu-items";
import {
  useConversationAgent,
  useConversationTitle,
} from "@/features/conversation/use-conversation-agent";
import { useConversationPlace } from "@/features/conversation/use-conversation-place";
import { ConnectionIndicator } from "@/features/sidebar/connection-indicator";
import { agentStatus, STATUS_LABEL } from "@/lib/agent-status";
import { formatCost, formatSeconds, formatTokens } from "@/lib/time";
import { useElapsed } from "@/lib/use-elapsed";
import { cn } from "@/lib/utils";
import { useConversation } from "@/store/context";
import { selectSubagentSpend, selectWorking } from "@/store/selectors";
import { phoneScrimClass, phoneSheetClass, SheetGrabber } from "./bottom-sheet";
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

/**
 * An action row (mockup `.act`): 48px, its icon in the lead column, › when it goes to another
 * page; `danger` in the error text colour. Rows that stay on the
 * page close the sheet first; the others leave it to the navigation (`useSheetBack`).
 */
function Action({ item, close }: { item: SessionMenuItem; close(): void }) {
  const Icon = item.icon;
  return (
    <li className="relative not-first:before:absolute not-first:before:top-0 not-first:before:right-4 not-first:before:left-11 not-first:before:h-px not-first:before:bg-border">
      <button
        type="button"
        disabled={item.disabled}
        onClick={() => {
          if (!item.navigates) close();
          item.run();
        }}
        className={cn(
          "flex h-12 w-full items-center gap-3 px-4 text-left text-[length:var(--fs-body)] leading-5 outline-none active:bg-chip focus-visible:bg-chip disabled:opacity-50",
          item.danger && "text-status-error-text",
        )}
      >
        <span
          className={cn(
            "flex w-4 shrink-0 justify-center",
            item.danger ? "text-status-error-text" : "text-muted-foreground",
          )}
        >
          <Icon aria-hidden className="size-(--ic-row)" />
        </span>
        <span className="min-w-0 flex-1 truncate">{item.label}</span>
        {item.navigates && (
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
  const agentId = useConversation((s) => s.agentId);
  const conversation = useConversationAgent();
  const { agent } = conversation;
  const title = useConversationTitle(conversation.session);
  const place = useConversationPlace(conversation);
  const working = useConversation(selectWorking);
  const elapsed = useElapsed(useConversation((s) => (working ? s.live.run.startedAt : undefined)));
  const dirty = useConversation((s) => s.gitStatus?.dirty === true);
  const usage = useConversation((s) => s.stats?.contextUsage);
  const cost = useConversation((s) => s.stats?.cost);
  const subagentSpend = useConversation(selectSubagentSpend);
  const ready = useConversation((s) => s.hydrated && s.agent.status === "ready");
  const openSheet = useConversationUi((s) => s.openSheet);
  const { items, stop } = useSessionMenuItems();
  const status = agentStatus(agent, working);

  return (
    <>
      <SheetGrabber />
      <div className="px-4 pb-4">
        <SheetTitle className="text-xl leading-7 font-semibold break-words">{title}</SheetTitle>
        <SheetDescription className="sr-only">Session details and actions</SheetDescription>
        <InfoLine lead={status === "working" ? <WorkingDots /> : <StatusDot status={status} />}>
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
          onClick={() => {
            close();
            openSheet(agentId, "stats");
          }}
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
        {items.map((item) => (
          <Action key={item.id} item={item} close={close} />
        ))}
      </ActionCard>
      {stop && (
        <div className="mt-3">
          <ActionCard>
            <Action item={stop} close={close} />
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
