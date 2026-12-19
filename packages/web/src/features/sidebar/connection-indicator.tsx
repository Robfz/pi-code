import { cn } from "@/lib/utils";
import { useLive } from "@/store/context";
import type { ConnectionState } from "@/store/conversation-store";

export const CONNECTION_LABEL: Record<ConnectionState, string> = {
  connecting: "Connecting",
  live: "Connected",
  reconnecting: "Reconnecting",
  offline: "Offline",
};

/**
 * Dot + label for the tab's one event stream: a neutral dot while connected (green is kept for
 * "done"), a pulsing faint one while connecting, red while offline. The label is visually hidden
 * while connected, and always when `compact` (the sidebar's footer and strip, which word it
 * themselves or not at all), which leaves it as the dot's tooltip.
 */
export function ConnectionIndicator({ compact = false }: { compact?: boolean }) {
  const connection = useLive((s) => s.connection);
  return (
    <span
      role="status"
      data-testid="connection"
      data-state={connection}
      title={CONNECTION_LABEL[connection]}
      className="flex items-center gap-1.5 text-xs text-muted-foreground"
    >
      <span
        className={cn(
          "size-2 rounded-full",
          connection === "live" && "bg-muted-foreground",
          (connection === "connecting" || connection === "reconnecting") &&
            "animate-pulse bg-status-idle",
          connection === "offline" && "bg-status-error",
        )}
      />
      <span className={cn((compact || connection === "live") && "sr-only")}>
        {CONNECTION_LABEL[connection]}
      </span>
    </span>
  );
}
