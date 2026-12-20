import { prBlockLabel, splitUserMessage } from "@pi-code/protocol";
import { ClockIcon, UndoIcon } from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { errorMessage, rpc } from "@/lib/api";
import { useConversation } from "@/store/context";
import { useDrafts } from "@/store/drafts";
import { selectQueue } from "@/store/selectors";

/** A queued text as shown: a `<pr>` prompt by its label, any other text as is. */
function queuedLabel(text: string): string {
  const { prs } = splitUserMessage(text);
  if (prs[0] !== undefined) return prBlockLabel(prs[0]);
  return text;
}

function joinTexts(texts: readonly string[]): string {
  return texts.filter((t) => t.trim() !== "").join("\n\n");
}

/**
 * Steering and follow-up messages waiting for the next turn (`live.queue`), ending in Stop & edit:
 * `clear_queue` then `abort`, with the queued texts put back in front of the draft. As a `chip`
 * (the phone's dock, mockup `.queued`): one floating pill with the first message, how many more
 * there are, and Stop & edit as its round button.
 */
export function QueueDisplay({ chip = false }: { chip?: boolean }) {
  const agentId = useConversation((s) => s.agentId);
  const queue = useConversation(selectQueue);
  const [stopping, setStopping] = useState(false);
  const items = [
    ...queue.steering.map((text) => ({ kind: "Steer", text })),
    ...queue.followUp.map((text) => ({ kind: "Queued", text })),
  ];
  if (items.length === 0) return null;

  async function stopAndEdit() {
    setStopping(true);
    try {
      const queued = await rpc(agentId, { type: "clear_queue" });
      const restored = [...(queued?.steering ?? []), ...(queued?.followUp ?? [])];
      const current = useDrafts.getState().drafts[agentId]?.text ?? "";
      useDrafts.getState().replace(agentId, joinTexts([...restored, current]));
      await rpc(agentId, { type: "abort" });
    } catch (error) {
      toast.error(errorMessage(error));
    } finally {
      setStopping(false);
    }
  }

  if (chip) {
    const [first] = items;
    return (
      <div
        data-testid="queue"
        className="flex h-(--chip-h) max-w-full items-center gap-3 self-start rounded-full bg-popover pr-1 pl-4 text-meta text-muted-foreground shadow-float"
      >
        <ClockIcon aria-hidden className="size-(--ic-row) shrink-0" />
        <span className="min-w-0 truncate">
          <b className="font-medium text-subtle-foreground">{first?.kind}</b>
          {" · "}
          {first && queuedLabel(first.text)}
        </span>
        {items.length > 1 && <span className="shrink-0 tabular-nums">+{items.length - 1}</span>}
        <button
          type="button"
          aria-label="Stop & edit"
          title="Stop & edit"
          disabled={stopping}
          onClick={() => void stopAndEdit()}
          className="relative flex size-7 shrink-0 items-center justify-center rounded-full text-faint-foreground outline-none after:absolute after:-inset-2 hover:bg-chip hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/50"
        >
          <UndoIcon aria-hidden className="size-(--ic-row)" />
        </button>
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-1">
      <ul data-testid="queue" aria-label="Queued messages" className="flex flex-col gap-1">
        {items.map((item, index) => (
          <li
            // biome-ignore lint/suspicious/noArrayIndexKey: queue texts may repeat
            key={index}
            className="flex min-w-0 items-center gap-2 rounded-lg bg-muted/50 px-2.5 py-1 text-xs"
          >
            <span className="shrink-0 font-medium text-muted-foreground">{item.kind}</span>
            <span className="min-w-0 truncate">{queuedLabel(item.text)}</span>
          </li>
        ))}
      </ul>
      <Button
        type="button"
        variant="ghost"
        size="xs"
        className="self-end font-normal text-muted-foreground hover:bg-accent dark:hover:bg-accent"
        disabled={stopping}
        onClick={() => void stopAndEdit()}
      >
        <UndoIcon /> Stop &amp; edit
      </Button>
    </div>
  );
}
