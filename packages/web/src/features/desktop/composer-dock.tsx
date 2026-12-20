import { type RefObject, useRef } from "react";
import { Composer } from "@/features/conversation/composer";
import { DockFade } from "@/features/conversation/dock-fade";
import { StatusChips, Widgets } from "@/features/conversation/extension-ui";
import { QueueDisplay } from "@/features/conversation/queue-display";
import { useDockHeight } from "@/features/conversation/use-dock-height";
import { cn } from "@/lib/utils";
import { useConversation } from "@/store/context";
import { ComposerStatus } from "./composer-status";

/**
 * The desktop conversation's composer dock (mockup `.ds-dock`), floating 16px above the main
 * panel's bottom in the transcript's column, under a fade into the panel (`dock-space`, set by the
 * panel): the queued messages, extension widgets, the extension status chips in a slim row, and
 * the composer card with its status (`ComposerStatus`). Its height goes to `--dock-h` on `shell`
 * (`useDockHeight`). While the conversation is empty (`centered`) it sits in the middle of the
 * panel, and slides down once it starts; only that way animates, so an empty conversation opens
 * centred.
 */
export function DesktopComposerDock({
  shell,
  scrollRef,
  centered,
  inert,
  onSubmit,
}: {
  shell: HTMLElement | null;
  scrollRef: RefObject<HTMLElement | null>;
  centered: boolean;
  inert?: boolean | undefined;
  onSubmit(): void;
}) {
  const dockRef = useRef<HTMLDivElement>(null);
  useDockHeight(dockRef, shell, scrollRef);
  const exited = useConversation((s) => s.agent.status === "exited");
  return (
    <>
      <DockFade to="var(--background)" />
      <div
        ref={dockRef}
        data-testid="composer-column"
        data-centered={centered || undefined}
        inert={inert}
        className={cn(
          "absolute inset-x-0 z-20 mx-auto flex w-full max-w-[46rem] flex-col gap-2 px-4 lg:px-6",
          centered
            ? "bottom-[calc(50%-var(--dock-h,0px)/2)]"
            : "bottom-(--dock-bottom) transition-[bottom] duration-300 ease-out motion-reduce:transition-none",
        )}
      >
        <QueueDisplay />
        <Widgets placement="aboveEditor" />
        <div className="px-2 empty:hidden">
          <StatusChips />
        </div>
        {!exited && <Composer onSubmit={onSubmit} status={<ComposerStatus />} />}
        <Widgets placement="belowEditor" />
      </div>
    </>
  );
}
