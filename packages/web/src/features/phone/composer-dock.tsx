import { type RefObject, useRef, useState } from "react";
import { Composer } from "@/features/conversation/composer";
import { Widgets } from "@/features/conversation/extension-ui";
import { QueueDisplay } from "@/features/conversation/queue-display";
import { useConversation } from "@/store/context";
import { EMPTY_DRAFT, useDrafts } from "@/store/drafts";
import { useDockHeight } from "./use-dock-height";

/**
 * The fade under a phone dock (`dock-space`): `--dock-space` tall, from transparent into `to`, the
 * surface the dock floats over, across its top 1.5rem.
 */
export function DockFade({ to }: { to: string }) {
  return (
    <div
      aria-hidden
      className="pointer-events-none absolute inset-x-0 bottom-0 z-10 h-(--dock-space)"
      style={{ backgroundImage: `linear-gradient(to bottom, transparent, ${to} 1.5rem)` }}
    />
  );
}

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
          if (!event.currentTarget.contains(event.relatedTarget)) setFocused(false);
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
