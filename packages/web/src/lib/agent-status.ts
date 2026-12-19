import type { AgentInfo } from "@pi-code/protocol";

/** The status vocabulary (`docs/design/09-ui-overhaul.md`, "Status vocabulary"). */
export type AgentStatusKind = "input" | "working" | "failed" | "finished" | "closed" | "idle";

export const STATUS_LABEL: Record<AgentStatusKind, string> = {
  input: "Needs input",
  working: "Working",
  failed: "Failed",
  finished: "Finished",
  closed: "Closed",
  idle: "Idle",
};

/**
 * A row's or conversation's status: `agent` is undefined for a session no agent holds; `working`
 * is true while the row's resume or restart is in flight, or while the open conversation's run is
 * active (`selectWorking`). The first match wins, so Needs input wins over a running run.
 */
export function agentStatus(agent: AgentInfo | undefined, working = false): AgentStatusKind {
  if (agent?.attention === "input" || agent?.status === "awaiting_trust") return "input";
  if (working || agent?.status === "starting" || agent?.isStreaming) return "working";
  if (agent?.attention === "failed") return "failed";
  if (agent?.attention === "finished") return "finished";
  if (agent === undefined || agent.status === "exited") return "closed";
  return "idle";
}
