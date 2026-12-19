import { useLayoutEffect, useRef, useState } from "react";
import { ComposerDock } from "@/features/phone/composer-dock";
import { PhoneConversationHeader } from "@/features/phone/conversation-header";
import { ReviewPane } from "@/features/review/review-pane";
import { useReviewStore } from "@/features/review/review-state";
import { useIsDesktop } from "@/lib/use-media-query";
import { ScrollRootContext } from "@/lib/use-near-viewport";
import { cn } from "@/lib/utils";
import { useConversation } from "@/store/context";
import { selectActiveBranch } from "@/store/selectors";
import { selectEmpty } from "@/store/turns";
import { ActionSheets } from "./action-sheets";
import { AgentStatePanel, TrustSheet } from "./agent-state";
import { Composer } from "./composer";
import { ConversationOutline } from "./conversation-outline";
import { DialogHost } from "./dialogs/dialog-host";
import { DocumentTitle, NoticeToaster, Widgets } from "./extension-ui";
import { ConversationHeader } from "./header";
import { QueueDisplay } from "./queue-display";
import { ScopedCoverProvider, useScopedCover } from "./scoped-overlay";
import { StatusBar } from "./status-bar";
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
 * `/agents/$agentId`: header, transcript + live part, composer area, dialogs; on desktop, the
 * conversation outline in the transcript's right margin when it fits and the review pane beside
 * them when open (the header's side-pane toggle). Phones take the phone shell's chrome instead
 * (`features/phone`): the round-button header with the session sheet, the transcript on a rounded
 * panel, and the composer floating in a dock over it. Files dropped on the conversation column
 * (not the pane) are attached to the draft while the composer takes input.
 */
export function ConversationScreen() {
  const scrollRef = useRef<HTMLDivElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const follow = useStickToBottom(scrollRef, contentRef);
  // Another branch's transcript: start at its end, following it.
  useBranchSwitch(follow.toBottom);
  const exited = useConversation((s) => s.agent.status === "exited");
  const desktop = useIsDesktop();
  const agentId = useConversation((s) => s.agentId);
  const pane = useReviewStore((s) => s.reviews[agentId]?.paneOpen ?? false) && desktop;
  const ready = useConversation((s) => s.hydrated && s.agent.status === "ready");
  // Desktop centres the composer of an empty conversation; the phone keeps it within thumb reach.
  const centered = useConversation(selectEmpty) && desktop;
  const attachFiles = useAttachFiles();
  const drop = useFileDrop(ready, (files) => void attachFiles(files));
  // Where desktop scopes the dialog and trust sheets, clear of the sidebar; on phones the dock
  // sets its height here.
  const [root, setRoot] = useState<HTMLDivElement | null>(null);
  // What such a sheet's overlay covers is inert while it's open: focus skips to the sidebar.
  const { covered, cover } = useScopedCover();
  const inert = covered || undefined;
  // One centred column for the transcript and the composer area; beside the review pane it
  // narrows to the space left.
  const column = "mx-auto flex w-full max-w-[46rem] flex-col px-4 lg:px-6";

  return (
    <div className="flex h-dvh">
      <div
        ref={setRoot}
        data-testid="conversation-column"
        {...drop.handlers}
        className={cn(
          "relative flex h-dvh min-w-0 flex-1 flex-col",
          !desktop && "dock-space overflow-clip bg-canvas-page",
          // Beside the pane, half of what the open sidebar leaves, whether the sidebar is open or
          // collapsed: collapsing it widens the pane only. Under Window Controls Overlay, the
          // header's distance from the window's right edge is the pane's width, the rest of what
          // the sidebar leaves. With the pane closed the header reaches the edge and its own
          // padding clears the controls.
          pane &&
            "flex-none [--conversation-width:calc((100vw-var(--sidebar-width))/2)] w-(--conversation-width) [--titlebar-right:calc(100vw-var(--titlebar-left,0px)-var(--conversation-width))]",
        )}
      >
        {desktop ? <ConversationHeader inert={inert} /> : <PhoneConversationHeader inert={inert} />}
        <div
          ref={scrollRef}
          data-testid="transcript-scroll"
          inert={inert}
          className={cn(
            "min-h-0 flex-1 overflow-y-auto overscroll-contain",
            // A size container for the outline's margin and height. Desktop only: containment
            // makes it the containing block of fixed descendants (the phone's selection bar).
            desktop
              ? "@container-size [scrollbar-gutter:stable_both-edges]"
              : "rounded-t-24 bg-background [scrollbar-width:none]",
          )}
        >
          {!desktop && (
            // Content scrolling under the panel's top edge fades out; a sticky layer rather than
            // a mask keeps the rounded corners.
            <div
              aria-hidden
              className="pointer-events-none sticky top-0 z-10 -mb-4 h-4 bg-[linear-gradient(var(--background),transparent)]"
            />
          )}
          <ScrollRootContext.Provider value={scrollRef}>
            <div
              ref={contentRef}
              data-testid="transcript-column"
              className={cn(
                column,
                "relative gap-4",
                desktop ? "py-4 lg:py-8" : "pt-6 pb-(--dock-space)",
              )}
            >
              {desktop && <ConversationOutline scrollRef={scrollRef} scrollTo={follow.scrollTo} />}
              <Transcript />
              <LiveSection />
              <AgentStatePanel />
            </div>
          </ScrollRootContext.Provider>
        </div>
        {desktop ? (
          <div
            data-testid="composer-column"
            inert={inert}
            className={cn(column, "gap-2 pt-2 pb-[max(0.5rem,env(safe-area-inset-bottom))]")}
          >
            <QueueDisplay />
            <Widgets placement="aboveEditor" />
            {!exited && <Composer onSubmit={follow.toBottom} />}
            <Widgets placement="belowEditor" />
            <StatusBar />
          </div>
        ) : (
          <ComposerDock
            shell={root}
            scrollRef={scrollRef}
            inert={inert}
            onSubmit={follow.toBottom}
          />
        )}
        {desktop && (
          // Matches the transcript's growth while empty, centring the composer; shrinking it
          // slides the composer down once the conversation starts. Only that way animates: an
          // empty conversation opens centred.
          <div
            data-testid="composer-spacer"
            className={cn(
              "min-h-0 basis-0",
              centered
                ? "grow"
                : "grow-0 transition-[flex-grow] duration-300 ease-out motion-reduce:transition-none",
            )}
          />
        )}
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
      </div>
      {pane && (
        // Roughly where the pane starts: mid-window, give or take the sidebar's width. Close
        // enough: it only matters for window controls on the left, which never reach that far.
        <div className="contents [--titlebar-left:50vw]">
          <ReviewPane agentId={agentId} />
        </div>
      )}
    </div>
  );
}
