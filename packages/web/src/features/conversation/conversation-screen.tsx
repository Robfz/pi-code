import { useLayoutEffect, useRef, useState } from "react";
import { DesktopComposerDock } from "@/features/desktop/composer-dock";
import { DesktopConversationHeader } from "@/features/desktop/conversation-header";
import { DesktopPanel } from "@/features/desktop/desktop-panel";
import { ComposerDock } from "@/features/phone/composer-dock";
import { PhoneConversationHeader } from "@/features/phone/conversation-header";
import { ReviewPane } from "@/features/review/review-pane";
import { usePaneOpen } from "@/features/review/review-state";
import { useIsDesktop } from "@/lib/use-media-query";
import { ScrollRootContext } from "@/lib/use-near-viewport";
import { cn } from "@/lib/utils";
import { useConversation } from "@/store/context";
import { selectActiveBranch } from "@/store/selectors";
import { selectEmpty } from "@/store/turns";
import { ActionSheets } from "./action-sheets";
import { AgentStatePanel, TrustSheet } from "./agent-state";
import { ConversationOutline } from "./conversation-outline";
import { DialogHost } from "./dialogs/dialog-host";
import { DocumentTitle, NoticeToaster } from "./extension-ui";
import { ScopedCoverProvider, useScopedCover } from "./scoped-overlay";
import { LiveSection } from "./transcript/live-section";
import { Transcript } from "./transcript/transcript";
import { useAttachFiles } from "./use-attach-files";
import { useFileDrop } from "./use-file-drop";
import { useStickToBottom } from "./use-stick-to-bottom";

/**
 * Calls `onSwitch` after the leaf moves off the branch it was on (the tree's Go here, from any
 * client), rather than along it. The screen stays mounted through such a move.
 */
function useBranchSwitch(onSwitch: () => void) {
  const leafId = useConversation((s) => s.transcript.leafId);
  const branch = useConversation(selectActiveBranch);
  const previous = useRef(leafId);
  useLayoutEffect(() => {
    const left = previous.current;
    previous.current = leafId;
    if (left !== null && left !== leafId && !branch.some((entry) => entry.id === left)) {
      onSwitch();
    }
  }, [leafId, branch, onSwitch]);
}

/**
 * `/agents/$agentId`: header, transcript + live part, composer area, dialogs, in each shell's
 * chrome. Desktop (`features/desktop`): the main panel with its header (title, run status,
 * folder · branch, the Review toggle, ⋮), the transcript and the composer dock floating over its
 * bottom in one centred column, the conversation outline in the transcript's right margin when it
 * fits, and the review pane as a second panel beside it when open. Phones (`features/phone`): the
 * round-button header with the session sheet, the transcript on a rounded panel, and the composer
 * floating in a dock over it. Files dropped on the conversation (not the pane) are attached to
 * the draft while the composer takes input.
 */
export function ConversationScreen() {
  const scrollRef = useRef<HTMLDivElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const follow = useStickToBottom(scrollRef, contentRef);
  // Another branch's transcript: start at its end, following it.
  useBranchSwitch(follow.toBottom);
  const desktop = useIsDesktop();
  const agentId = useConversation((s) => s.agentId);
  const pane = usePaneOpen(agentId) && desktop;
  const ready = useConversation((s) => s.hydrated && s.agent.status === "ready");
  // Desktop centres the composer of an empty conversation; the phone keeps it within thumb reach.
  const empty = useConversation(selectEmpty);
  const attachFiles = useAttachFiles();
  const drop = useFileDrop(ready, (files) => void attachFiles(files));
  // Where desktop scopes the dialog and trust sheets, clear of the sidebar, and where both docks
  // set their height.
  const [root, setRoot] = useState<HTMLElement | null>(null);
  // What such a sheet's overlay covers is inert while it's open: focus skips to the sidebar.
  const { covered, cover } = useScopedCover();
  const inert = covered || undefined;

  const transcript = (
    <div
      ref={scrollRef}
      data-testid="transcript-scroll"
      inert={inert}
      className={cn(
        "min-h-0 flex-1 overflow-y-auto overscroll-contain",
        // A size container for the outline's margin and height. Desktop only: containment makes
        // it the containing block of fixed descendants (the phone's selection bar).
        desktop
          ? "@container-size [scrollbar-gutter:stable_both-edges]"
          : "rounded-t-24 bg-background [scrollbar-width:none]",
      )}
    >
      {!desktop && (
        // Content scrolling under the panel's top edge fades out; a sticky layer rather than a
        // mask keeps the rounded corners.
        <div
          aria-hidden
          className="pointer-events-none sticky top-0 z-10 -mb-4 h-4 bg-[linear-gradient(var(--background),transparent)]"
        />
      )}
      <ScrollRootContext.Provider value={scrollRef}>
        {/* One centred column for the transcript and the composer dock; beside the review pane
            it narrows to the space left. */}
        <div
          ref={contentRef}
          data-testid="transcript-column"
          className="relative mx-auto flex w-full max-w-[46rem] flex-col gap-4 px-4 pt-6 pb-(--dock-space) lg:px-6"
        >
          {desktop && <ConversationOutline scrollRef={scrollRef} scrollTo={follow.scrollTo} />}
          <Transcript />
          <LiveSection />
          <AgentStatePanel />
        </div>
      </ScrollRootContext.Provider>
    </div>
  );
  const overlays = (
    <>
      <ScopedCoverProvider value={cover}>
        <DialogHost container={desktop ? root : undefined} />
        <TrustSheet container={desktop ? root : undefined} />
      </ScopedCoverProvider>
      <ActionSheets />
      <NoticeToaster />
      <DocumentTitle />
      {drop.over && (
        <div className="pointer-events-none absolute inset-0 z-40 flex items-center justify-center border-2 border-dashed border-ring bg-background/80 text-sm text-muted-foreground">
          Drop files to attach
        </div>
      )}
    </>
  );

  if (!desktop) {
    return (
      <div
        ref={setRoot}
        data-testid="conversation-column"
        {...drop.handlers}
        className="dock-space relative flex h-dvh min-w-0 flex-1 flex-col overflow-clip bg-canvas-page"
      >
        <PhoneConversationHeader inert={inert} />
        {transcript}
        <ComposerDock shell={root} scrollRef={scrollRef} inert={inert} onSubmit={follow.toBottom} />
        {overlays}
      </div>
    );
  }
  return (
    <div className="flex min-h-0 flex-1 gap-(--panel-gap)">
      <DesktopPanel
        ref={setRoot}
        data-testid="conversation-column"
        {...drop.handlers}
        className={cn(
          "dock-space",
          // Under Window Controls Overlay, the header's distance from the window's right edge:
          // the shell's gap, and the pane beside it while open.
          pane
            ? "[--titlebar-right:calc(var(--pane-width)+2*var(--panel-gap))]"
            : "[--titlebar-right:var(--panel-gap)]",
        )}
      >
        <DesktopConversationHeader inert={inert} />
        {transcript}
        <DesktopComposerDock
          shell={root}
          scrollRef={scrollRef}
          centered={empty}
          inert={inert}
          onSubmit={follow.toBottom}
        />
        {overlays}
      </DesktopPanel>
      {pane && <ReviewPane agentId={agentId} />}
    </div>
  );
}
