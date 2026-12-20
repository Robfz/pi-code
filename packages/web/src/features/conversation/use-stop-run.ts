import { useCallback, useState } from "react";
import { toast } from "sonner";
import { errorMessage, rpc } from "@/lib/api";
import { useConversation } from "@/store/context";

/** Stops the conversation's run (`abort`); `stopping` while the request runs. Failures toast. */
export function useStopRun(): { stop(): Promise<void>; stopping: boolean } {
  const agentId = useConversation((s) => s.agentId);
  const [stopping, setStopping] = useState(false);
  const stop = useCallback(async () => {
    setStopping(true);
    try {
      await rpc(agentId, { type: "abort" });
    } catch (error) {
      toast.error(errorMessage(error));
    } finally {
      setStopping(false);
    }
  }, [agentId]);
  return { stop, stopping };
}
