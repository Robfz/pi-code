import { agentLayout } from "@/features/catalog/listing-groups";
import type { ConversationAgent } from "@/features/conversation/use-conversation-agent";
import { baseName } from "@/lib/content";
import { useConversation } from "@/store/context";

/**
 * Where the conversation runs (its agent and session from `useConversationAgent`): its repo's
 * name (the folder's, outside a layout repo) and the branch from its git status; each undefined
 * until known.
 */
export function useConversationPlace({ agent, session }: ConversationAgent): {
  repo?: string;
  branch?: string;
} {
  const branch = useConversation((s) => s.gitStatus?.branch ?? undefined);
  const path = agentLayout(agent, session)?.repo ?? agent.cwd;
  return {
    ...(path !== "" && { repo: baseName(path) }),
    ...(branch !== undefined && { branch }),
  };
}
