import { toast } from "sonner";
import { errorMessage } from "@/lib/api";
import { useConversation } from "@/store/context";
import { useDrafts } from "@/store/drafts";
import { type Attachment, prepareAttachment } from "./attachments";

/**
 * Adds files to the conversation's draft attachments (`prepareAttachment`); each file that
 * can't be attached is a toast.
 */
export function useAttachFiles(): (files: File[]) => Promise<void> {
  const agentId = useConversation((s) => s.agentId);
  const supportsImages = useConversation((s) => s.state?.model?.input.includes("image") === true);
  return async (files) => {
    if (files.length === 0) return;
    const results = await Promise.allSettled(
      files.map((file) => prepareAttachment(file, supportsImages)),
    );
    const added: Attachment[] = [];
    for (const result of results) {
      if (result.status === "fulfilled") added.push(result.value);
      else toast.error(errorMessage(result.reason));
    }
    if (added.length === 0) return;
    const { drafts, setAttachments } = useDrafts.getState();
    setAttachments(agentId, [...(drafts[agentId]?.attachments ?? []), ...added]);
  };
}
