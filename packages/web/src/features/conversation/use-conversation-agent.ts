import type { AgentInfo, StreamedSession } from "@pi-code/protocol";
import { agentSession } from "@/features/catalog/listing-groups";
import { conversationTitle } from "@/features/sidebar/sidebar-model";
import { useConversation, useLive } from "@/store/context";
import { selectSessionName } from "@/store/selectors";

export interface ConversationAgent {
  agent: AgentInfo;
  session: StreamedSession | undefined;
}

/**
 * The conversation's agent and its session as the overview streams them. The overview's agent
 * wins: it tracks the agent's current session file, the store's copy its snapshot's.
 */
export function useConversationAgent(): ConversationAgent {
  const agentId = useConversation((s) => s.agentId);
  const storeAgent = useConversation((s) => s.agent);
  const agent = useLive((s) => s.agents[agentId]) ?? storeAgent;
  const session = useLive((s) => agentSession(agent, s.sessions));
  return { agent, session };
}

/** The conversation's displayed title (`conversationTitle`) for its resolved `session`. */
export function useConversationTitle(session: StreamedSession | undefined): string {
  return conversationTitle(useConversation(selectSessionName), session);
}
