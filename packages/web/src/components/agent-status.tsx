import {
  CheckIcon,
  CircleCheckIcon,
  CircleDashedIcon,
  CircleIcon,
  CircleXIcon,
  LoaderCircleIcon,
  type LucideIcon,
  MessageCircleQuestionIcon,
} from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { type AgentStatusKind, STATUS_LABEL } from "@/lib/agent-status";
import { cn } from "@/lib/utils";

const DOT: Record<Exclude<AgentStatusKind, "working" | "closed">, string> = {
  input: "bg-status-input ring-3 ring-status-input/15",
  failed: "bg-status-error",
  finished: "bg-status-done",
  idle: "bg-status-idle",
};

const BADGE: Record<AgentStatusKind, { icon: LucideIcon; className: string }> = {
  input: { icon: MessageCircleQuestionIcon, className: "text-status-input-text" },
  working: {
    icon: LoaderCircleIcon,
    className: "text-status-working [&>svg]:text-muted-foreground",
  },
  failed: { icon: CircleXIcon, className: "text-status-error-text" },
  finished: { icon: CircleCheckIcon, className: "text-status-done-text" },
  closed: { icon: CircleDashedIcon, className: "text-muted-foreground" },
  idle: { icon: CircleIcon, className: "text-muted-foreground" },
};

/** Dense status mark (the sidebar): a spinner for Working, a dot otherwise, nothing when Closed. */
export function StatusMark({ status }: { status: AgentStatusKind }) {
  if (status === "closed") return null;
  const label = STATUS_LABEL[status];
  if (status === "working") {
    return (
      <span role="img" aria-label={label} title={label} className="flex">
        <LoaderCircleIcon aria-hidden className="size-3 animate-spin text-muted-foreground" />
      </span>
    );
  }
  return (
    <span
      role="img"
      aria-label={label}
      title={label}
      className={cn("size-[7px] rounded-full", DOT[status])}
    />
  );
}

const LEAD_DOT: Record<Exclude<AgentStatusKind, "finished">, string> = {
  working: "bg-brand halo",
  input: "bg-status-input shadow-[0_0_0_4px_var(--status-input-soft)]",
  failed: "bg-status-error",
  idle: "shadow-[inset_0_0_0_1.5px_var(--faint-foreground)]",
  closed: "shadow-[inset_0_0_0_1.5px_var(--faint-foreground)]",
};

/**
 * A row's status in its 16px lead column (the inbox rows): an accent dot pulsing a halo for
 * Working, an amber dot with a still halo for Needs input, a red dot for Failed, a green check for
 * Finished (so green and amber are never the only difference), a hollow ring for Idle and Closed.
 */
export function StatusDot({ status }: { status: AgentStatusKind }) {
  const label = STATUS_LABEL[status];
  return (
    <span
      role="img"
      aria-label={label}
      title={label}
      data-status={status}
      className="flex size-4 shrink-0 items-center justify-center"
    >
      {status === "finished" ? (
        <CheckIcon aria-hidden strokeWidth={3.5} className="size-3 text-status-done" />
      ) : (
        <span className={cn("size-2 rounded-full", LEAD_DOT[status])} />
      )}
    </span>
  );
}

/** Roomy status badge (the session lists of `/sessions` and Share): the status's icon and word. */
export function StatusBadge({
  status,
  className,
}: {
  status: AgentStatusKind;
  className?: string;
}) {
  const { icon: Icon, className: color } = BADGE[status];
  return (
    <Badge variant="outline" data-status={status} className={cn(color, className)}>
      <Icon aria-hidden className={cn(status === "working" && "animate-spin")} />
      {STATUS_LABEL[status]}
    </Badge>
  );
}
