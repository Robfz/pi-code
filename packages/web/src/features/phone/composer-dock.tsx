import { type RefObject, useRef, useState } from "react";
import { Composer } from "@/features/conversation/composer";
import { DockFade } from "@/features/conversation/dock-fade";
import { Widgets } from "@/features/conversation/extension-ui";
import { QueueDisplay } from "@/features/conversation/queue-display";
import { useDockHeight } from "@/features/conversation/use-dock-height";
import { useConversation } from "@/store/context";
import { EMPTY_DRAFT, useDrafts } from "@/store/drafts";

/**
 * The phone conversation's composer dock (mockup `.ph-dock`), floating over the transcript above
 * the bottom safe area, under a fade into the panel (`dock-space`, set by the shell): the queued
 * messages as a chip, extension widgets and the composer, a pill at rest and the card while
 * focused, holding a draft or attachments, or without a model (the card has the model chip). Its
 * height goes to `--dock-h` on `shell` (`useDockHeight`).
 */
export function ComposerDock({
  shell,
  scrollRef,
  inert,
  onSubmit,
}: {
  shell: HTMLElement | null;
  scrollRef: RefObject<HTMLElement | null>;
  inert?: boolean | undefined;
  onSubmit(): void;
}) {
  const dockRef = useRef<HTMLDivElement>(null);
  useDockHeight(dockRef, shell, scrollRef);
  const agentId = useConversation((s) => s.agentId);
  const exited = useConversation((s) => s.agent.status === "exited");
  const drafted = useDrafts((s) => {
    const draft = s.drafts[agentId] ?? EMPTY_DRAFT;
    return draft.text !== "" || draft.attachments.length > 0;
  });
  // pi reports no model: the card shows, for its model chip.
  const needsModel = useConversation((s) => s.state !== null && !s.state.model);
  const [focused, setFocused] = useState(false);
  return (
    <>
      <DockFade to="var(--background)" />
      {/* biome-ignore lint/a11y/noStaticElementInteractions: only follows focus within the dock */}
      <div
        ref={dockRef}
        data-testid="composer-column"
        inert={inert}
        onFocus={() => setFocused(true)}
        onBlur={(event) => {
          const dock = event.currentTarget;
          if (dock.contains(event.relatedTarget)) return;
          if (event.relatedTarget !== null) {
            setFocused(false);
            return;
          }
          // A tapped button that takes no focus (WebKit) leaves no `relatedTarget`, and its click
          // comes after this blur: collapsing now would move the card's buttons from under it.
          setTimeout(() => {
            if (!dock.contains(document.activeElement)) setFocused(false);
          }, 0);
        }}
        className="absolute inset-x-0 bottom-(--dock-bottom) z-20 mx-auto flex w-full max-w-[46rem] flex-col gap-2 px-4"
      >
        <QueueDisplay chip />
        <Widgets placement="aboveEditor" />
        {!exited && (
          <Composer
            variant={focused || drafted || needsModel ? "card" : "pill"}
            onSubmit={onSubmit}
          />
        )}
        <Widgets placement="belowEditor" />
      </div>
    </>
  );
}
