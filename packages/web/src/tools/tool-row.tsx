import { CircleAlertIcon } from "lucide-react";
import type { ComponentProps, ReactNode } from "react";
import { CollapsibleRow } from "@/components/collapsible-row";
import { WorkingDots } from "@/components/working-dots";
import { toolResultText } from "@/lib/content";
import { cwdRelative, splitPath } from "@/lib/paths";
import { formatDuration, formatSeconds } from "@/lib/time";
import { useElapsed } from "@/lib/use-elapsed";
import { cn } from "@/lib/utils";
import { useConversationCwd } from "@/store/context";
import { CuratorButton, isActive } from "./common";
import type { ToolLabel, ToolResultPayload, ToolStatus } from "./registry";

export interface ToolRowProps extends Omit<ComponentProps<"div">, "children"> {
  label: ToolLabel;
  status: ToolStatus;
  /** First line of a failed call's error. */
  error?: string;
  durationMs?: number;
  /** Start of a running call (server clock): the tail counts up from it. */
  startedAt?: number;
  curatorUrl?: string;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  /** Inside a card (a subagent's calls): see `CollapsibleRow`. */
  nested?: boolean;
  /** The renderer's body; a row without one doesn't toggle. */
  children?: ReactNode;
}

/** First non-empty line of a failed call's output. */
export function errorLine(result: ToolResultPayload | undefined): string | undefined {
  return toolResultText(result)
    .split("\n")
    .map((line) => line.trim())
    .find((line) => line !== "");
}

function PathTarget({ path }: { path: string }) {
  // Directories inside the conversation's folder read relative to it.
  const { base, dir } = splitPath(cwdRelative(path, useConversationCwd()));
  return (
    <span data-slot="row-target" className="flex min-w-0 items-baseline gap-1.5 overflow-hidden">
      <span className="shrink-0 text-subtle-foreground">{base}</span>
      {dir && (
        <span className="hidden min-w-0 truncate text-faint-foreground lg:inline">{dir}</span>
      )}
    </span>
  );
}

/** `dir` before a command (dropped when it's the conversation's folder), relative to the folder. */
function CodeTarget({ text, dir, className }: { text: string; dir?: string; className?: string }) {
  const cwd = useConversationCwd();
  const trimmed = dir && dir.length > 1 ? dir.replace(/\/+$/, "") : dir;
  const shownDir =
    trimmed === undefined || trimmed === "." || trimmed === cwd.replace(/\/+$/, "")
      ? undefined
      : cwdRelative(trimmed, cwd);
  const code = (
    <span
      data-slot={shownDir ? undefined : "row-target"}
      className={cn("min-w-0 truncate font-mono text-mono text-muted-foreground", className)}
    >
      {text}
    </span>
  );
  if (!shownDir) return code;
  return (
    <span data-slot="row-target" className="flex min-w-0 items-baseline gap-1.5 overflow-hidden">
      <span className="min-w-0 truncate text-faint-foreground">{shownDir}</span>
      {code}
    </span>
  );
}

function Target({
  target,
  className,
}: {
  target: NonNullable<ToolLabel["target"]>;
  className?: string;
}) {
  if (target.kind === "path") return <PathTarget path={target.text} />;
  if (target.kind === "code") {
    return <CodeTarget text={target.text} dir={target.dir} className={className} />;
  }
  return (
    <span
      data-slot="row-target"
      className={cn("min-w-0 truncate text-subtle-foreground", className)}
    >
      {target.text}
    </span>
  );
}

/**
 * One tool call as a step line, `[icon] Verb target meta … duration ›`, over the renderer's body
 * in a card. While it runs the icon gives way to the working dots.
 */
export function ToolRow({
  label,
  status,
  error,
  durationMs,
  startedAt,
  curatorUrl,
  open,
  onOpenChange,
  nested,
  children,
  className,
  ...rest
}: ToolRowProps) {
  const active = isActive(status);
  const failed = status === "error";
  const ultraspawn = label.tone === "ultraspawn";
  const elapsed = useElapsed(active && durationMs === undefined ? startedAt : undefined);
  const duration =
    durationMs !== undefined
      ? formatDuration(durationMs)
      : elapsed !== undefined
        ? formatSeconds(elapsed)
        : undefined;
  const Icon = failed ? CircleAlertIcon : label.icon;
  const hasMeta = label.meta !== undefined && label.meta !== null && label.meta !== "";

  return (
    <CollapsibleRow
      {...rest}
      data-tone={label.tone}
      className={className}
      open={open}
      onOpenChange={onOpenChange}
      nested={nested}
      icon={
        active && !ultraspawn ? (
          <WorkingDots />
        ) : (
          <Icon className={cn(failed ? "text-status-error" : ultraspawn && "text-ultraspawn")} />
        )
      }
      label={
        <>
          <span
            data-slot="row-verb"
            className={cn(
              "shrink-0 font-medium",
              active
                ? cn("shimmer", ultraspawn && "shimmer-ultraspawn")
                : failed
                  ? "text-status-error-text"
                  : ultraspawn
                    ? "text-ultraspawn"
                    : "text-subtle-foreground",
            )}
          >
            {label.verb}
          </span>
          {label.target && label.target.text !== "" && (
            <Target target={label.target} className={ultraspawn ? "text-ultraspawn" : undefined} />
          )}
          {(hasMeta || error) && (
            <span
              data-slot="row-meta"
              className={cn(
                ultraspawn ? "text-ultraspawn" : "text-muted-foreground",
                "tabular-nums",
                error ? "min-w-0 truncate" : "shrink-0",
              )}
            >
              {label.meta}
              {error && `${hasMeta ? " · " : ""}${error}`}
            </span>
          )}
        </>
      }
      tail={duration}
      collapsed={
        curatorUrl && (
          <div className="flex py-1 pl-(--label-col)">
            <CuratorButton url={curatorUrl} />
          </div>
        )
      }
    >
      {children !== undefined && children !== null && (
        <div
          data-slot="tool-body"
          className="mb-2 min-w-0 overflow-hidden rounded-16 bg-fill px-(--inset) py-3 text-sm"
        >
          {children}
        </div>
      )}
    </CollapsibleRow>
  );
}
