import { cn } from "@/lib/utils";
import { useLive } from "@/store/context";
import type { ConnectionState } from "@/store/conversation-store";

const LABELS: Record<ConnectionState, string> = {
  connecting: "Connecting",
  live: "Live",
  reconnecting: "Reconnecting",
  offline: "Offline",
};

/**
 * Dot + label for the tab's one event stream: the label is visually hidden while live, and
 * always when `compact` (the collapsed strip), which leaves it as the dot's tooltip.
 */
export function ConnectionIndicator({ compact = false }: { compact?: boolean }) {
  const connection = useLive((s) => s.connection);
  return (
    <span
      role="status"
      data-testid="connection"
      data-state={connection}
      title={LABELS[connection]}
      className="flex items-center gap-1.5 text-xs text-muted-foreground"
    >
      <span
        className={cn(
          "size-2 rounded-full",
          connection === "live" && "bg-status-online",
          (connection === "connecting" || connection === "reconnecting") &&
            "animate-pulse bg-status-idle",
          connection === "offline" && "bg-status-error",
        )}
      />
      <span className={cn((compact || connection === "live") && "sr-only")}>
        {LABELS[connection]}
      </span>
    </span>
  );
}
