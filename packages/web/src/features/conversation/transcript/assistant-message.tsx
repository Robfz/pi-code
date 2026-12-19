import { type AssistantMessage, effectiveStopReason, findCodeRefs } from "@pi-code/protocol";
import { CircleAlertIcon, SquareIcon } from "lucide-react";
import { Markdown } from "@/components/markdown";
import { useOpenPr, useOpenReference } from "@/features/review/open-reference";
import { useConversation } from "@/store/context";

/** Error / stopped / truncated footer of a finished assistant message. */
export function StopReasonNotice({
  message,
}: {
  message: Pick<AssistantMessage, "stopReason" | "errorMessage">;
}) {
  const reason = effectiveStopReason(message);
  if (reason === "error") {
    return (
      <div
        role="alert"
        data-testid="assistant-error"
        className="flex items-start gap-3 rounded-12 bg-status-error-soft px-(--inset) py-3 text-sm text-status-error-text"
      >
        <CircleAlertIcon className="mt-0.5 size-(--ic-row) shrink-0" />
        <span className="break-words">{message.errorMessage ?? "The model returned an error"}</span>
      </div>
    );
  }
  if (reason === "aborted") {
    return (
      <div
        data-testid="assistant-aborted"
        className="flex items-center gap-2 text-meta text-muted-foreground"
      >
        <SquareIcon className="size-(--ic-meta)" /> Stopped
      </div>
    );
  }
  if (reason === "length") {
    return <div className="text-meta text-muted-foreground">Output truncated (token limit)</div>;
  }
  return null;
}

/**
 * Assistant text (Streamdown). Line and PR references in it are clickable (`span[data-code-ref]`,
 * `span[data-pr-ref]`, handled here by delegation), streaming or not: switching `refs` when
 * the text finishes would parse every block of it again. Links to PRs of the folder's GitHub
 * repo (`gitStatus.repo`) are PR references too.
 */
export function AssistantText({ text, streaming = false }: { text: string; streaming?: boolean }) {
  const openReference = useOpenReference();
  const openPr = useOpenPr();
  const repo = useConversation((s) => s.gitStatus?.repo);
  /** Opens the reference `target` is in; `false` when it isn't in one. */
  const openAt = (target: EventTarget): boolean => {
    const element = (target as Element).closest("[data-code-ref], [data-pr-ref]");
    const pr = Number(element?.getAttribute("data-pr-ref"));
    if (pr > 0) {
      openPr(pr);
      return true;
    }
    const ref = element && findCodeRefs(element.textContent ?? "")[0];
    if (!ref) return false;
    openReference(ref);
    return true;
  };
  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: delegates for the role="button" references inside
    <div
      data-testid="assistant-text"
      className="assistant-prose min-w-0"
      onClick={(event) => openAt(event.target)}
      onKeyDown={(event) => {
        if (event.key === "Enter" && openAt(event.target)) event.preventDefault();
      }}
    >
      <Markdown text={text} streaming={streaming} refs repo={repo} />
    </div>
  );
}
