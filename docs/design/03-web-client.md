# Web client design

React SPA, mobile-first, installable PWA, with two shells, the phone's and the desktop's at ≥1024px. Source: `packages/web`. The live registry, desktop shell, sidebar and layout are specified in [`05-desktop.md`](05-desktop.md), listing groups and worktree actions in [`06-worktrees.md`](06-worktrees.md), the review panel, draft store and line references in [`07-code-review.md`](07-code-review.md), Stop and Delete in [`08-delete-sessions.md`](08-delete-sessions.md), and the look and feel (tokens, typography, motion, turns, tool rows, thinking, density, the composer and its model picker) in [`09-ui-overhaul.md`](09-ui-overhaul.md); this document summarizes them.

| Concern | Choice |
|---|---|
| Build | Vite, TypeScript |
| Routing | TanStack Router (code-based route tree) |
| Server data | TanStack Query (catalog, session search, models, commands, git diff, branches, file search and content, health) |
| Live state | `LiveRegistry`: one `GET /api/stream` EventSource per tab feeding a Zustand overview and one Zustand store per opened conversation, through the shared reducer |
| Client state | Zustand: composer drafts per conversation (`store/drafts.ts`), review state per conversation (`features/review/review-state.ts`), UI preferences |
| UI | Tailwind v4 + shadcn/ui on the tokens of [`09-ui-overhaul.md`](09-ui-overhaul.md); Geist Sans and JetBrains Mono (Geist Mono as its fallback), bundled; the Latin subsets precached, the others cached on first use |
| Markdown / code | Streamdown + Shiki (`lib/code-highlighter.ts`: loaded on demand, with a theme on the palette's `--syntax-*` tokens, highlighting in slices that yield to the main thread; grammars are lazy chunks, cached on first use) |
| Diffs | `@git-diff-view/react` (always unified) |
| PWA | `vite-plugin-pwa`, `injectManifest` strategy (custom service worker) |
| API client | Typed `fetch` wrapper per route (`src/lib/api.ts`, types from `@pi-code/protocol`) + `EventSource` |

## Routes

| Path | Screen |
|---|---|
| `/` | Phone: the inbox (below). Desktop: "Pick a conversation or start a new one" with a New conversation button |
| `/sessions` | All sessions, filterable by project (`?cwd=`), in listing groups; the inbox's Search on phones |
| `/agents/$agentId` | Conversation |
| `/agents/$agentId/tree` | Session tree (phone). On desktop it opens the review pane on its Tree tab and replaces itself with `/agents/$agentId` |
| `/agents/$agentId/diff` | Review page (phone): the review panel's Changes and Files tabs, then a tab per open PR. On desktop it opens the review pane and replaces itself with `/agents/$agentId` |
| `/share` | Share-target landing (`?title&text&url`) |
| `/settings` | Notifications permission, transcript density, theme, palette, about |

The index screen (the inbox on phones) and the conversation are in the entry chunk; the other screens are lazy route components (`lazyRouteComponent`), loaded on first visit or on hovering a link to them, with a "Loading…" fallback when that takes a while. Third-party code sits in vendor chunks (React, Radix, TanStack, Streamdown with unified/remark/rehype), so an app-only deploy keeps their hashes.

"New conversation" opens the **project picker**: recent projects (`GET /api/projects`, in listing groups) plus a path field with autocomplete (`GET /api/fs/dirs`), then `POST /api/agents { cwd }`. Opening a session from a list calls `POST /api/agents { sessionFile }` and navigates to the agent (existing agent if already open).

## Shell and sidebar

`AppShell` wraps every route (offline banner, badge sync, service-worker messages, `WorktreeActionsProvider`, `DeleteConversationProvider`, the keyboard shortcuts) and switches on `(min-width: 1024px)` (`useIsDesktop`). One app, two shells: each screen picks its shell's chrome once (`features/desktop`, `features/sidebar`, `features/phone`) around the shared, layout-agnostic components (rows, transcript, composer, review panel, the session actions).

| | Desktop (≥1024px, mockup screen E) | Phone (<1024px) |
|---|---|---|
| Shell | The sidebar on the backdrop, the screens' rounded panels (`DesktopPanel`) inset 8px, each with a 60px header (`PanelHeader`) | The phone shell (`features/phone`, below): round-button headers on a backdrop, no sidebar |
| Sidebar | 280px, shown on load: the search button (command palette), filter chips, Needs you, Active, the folder groups; collapses to a 52px strip (its toggle, ⌘B); not persisted | None: the inbox lists the conversations |
| `/` | A panel: "Pick a conversation or start a new one" and New conversation | The inbox |
| Back | None on the conversation, sessions and placeholder screens (the sidebar is the way back); settings: back to the previous page (`useCanGoBack`), Home when settings is the first page | Every screen but the inbox: a round back button (`PhoneBackButton`) |
| Settings | The sidebar's footer, the strip | The inbox header, the session sheet |
| Conversation column | Centred in the main panel, `max-w-[46rem]` with `px-6`, the composer floating over its bottom; fits the panel beside the review pane | Centred, `max-w-[46rem]` with `px-4`, on a rounded panel under the header, the composer floating over it |
| Session actions | The header's ⋮ menu | The session sheet |
| Review panel | A panel beside the main one (Changes, Files, Tree, then a tab per open PR), from the header's Review toggle, the ⋮ menu, `/diff`, `/tree`, a `#N` reference, a sent message naming PRs or the changed-files card | `/agents/$agentId/diff` page (Changes, Files, then the open PRs), from the session sheet's Review changes, `/diff`, a `#N` reference or the changed-files card; the tree is its own page |

The desktop sidebar ([`05-desktop.md`](05-desktop.md), "Sidebar") reads `live`:

- **Rows:** every agent in `live.agents`, exited included, plus every session no agent holds (matched by `sessionFile`), in listing groups (below), from `overviewGroups`; pinned repos first, by label, then groups and rows by their last prompt ([`05-desktop.md`](05-desktop.md), "Ordering"). Every row is listed in its group (`buildSidebarList`), and also under "Needs you" while needing input or failed, else under "Active" while its agent is live. Group label: folder basename, with the parent's prepended when two top-level groups share it; the branch from `live.branches` beside it while the folder has a live agent. A repo with linked worktrees lists a row per checkout over its conversations.
- **Row:** the shared two-line row (`ConversationRowContent`, as the inbox's at desktop sizes): `StatusDot`, title, and the meta line (status, else branch or checkout, the folder under Needs you and Active, the relative time at its end, refreshed every 60 s); one line with Compact density. The route's conversation's row is accent-tinted.
- **Search and filters:** the search button opens the command palette ([`10-keyboard.md`](10-keyboard.md), "Command palette"), which finds conversations and folders and runs commands; the chips All, Working, Needs you and Done filter as the inbox's tiles (`tileOf`), with their counts.
- **Collapse and pins:** clicking a group label's title collapses or expands it (Radix Collapsible, 150 ms); a collapsed label shows its hidden rows' `StatusMark`s. Repo labels have a pin toggle. Both are server state, shared by every client ([`05-desktop.md`](05-desktop.md), "Sidebar").
- **Actions:** New conversation (project picker) beside the search button; `+` → `POST /api/agents { cwd }` on folder labels and checkout rows (none in a missing folder or a container); "Pin" and "New worktree" on repo labels, "Remove worktree" on linked and missing worktree rows; `×` (Delete) on every row. A live row navigates to its agent; an exited agent's row restarts it (`POST /api/agents/:id/restart`) then navigates; a session row resumes it (`useOpenConversation`, `features/catalog/open-conversation.tsx`).
- **Footer:** the connection (a neutral dot), the live agents' count, Keyboard shortcuts, Toggle sidebar and Settings.

### Listing groups and worktrees

Every listing (sidebar, inbox, `/sessions`, the picker's recent projects) goes through `groupListing` (`features/catalog/listing-groups.ts`): items without `layout` form folder groups by cwd; items of a layout repo ([`06-worktrees.md`](06-worktrees.md)) form one repo group keyed by `RepoLayout.repo`, with the container's own items under its header and one sub-group per checkout, the main checkout first (labelled `main` when it is the repo's folder, in the `.worktrees` layout). In a missing worktree, exited agents and the sessions no live agent holds are disabled.

`WorktreeActionsProvider` (`features/worktrees/worktree-actions.tsx`) owns the "New worktree" sheet (`POST /api/worktrees`, then navigate to the new agent) and the "Remove worktree" confirmations (`DELETE /api/worktrees`, a second confirmation and `force` on `worktree_dirty`); header buttons reach it through `useWorktreeActions`.

### Delete

`DeleteConversationProvider` (`features/sessions/delete-conversation.tsx`) owns the "Delete {title}?" dialog ("It moves to the Trash, and pi stops if it's running.", Cancel and Delete); the sidebar's and `/sessions`' rows (their `×`, `DeleteButton`, labelled "Delete {title} ({folder})"), the desktop ⋮ menu and the phone session sheet (Delete conversation) reach it through `useDeleteConversation`. Delete is `deleteSession(file)` (`DELETE /api/sessions`, which closes the agents holding the file), or `DELETE /api/agents/:id` for an agent without a session file yet; then the agent is `drop`ped and the `sessions` and `projects` queries are invalidated. Deleting the conversation on screen navigates to `/folder?cwd=` in its place ([`12-worktree-tabs.md`](12-worktree-tabs.md), "Delete"). A `×` is disabled while its own request runs; failures show a toast; success shows nothing. Stopping a run is the composer's Stop (`abort`, Esc), the ⋮ menu's and the session sheet's Stop run (`useStopRun`).

## Phone shell

Below the desktop breakpoint the screens take the phone shell's chrome (`features/phone`; mockup [`mockups/redesign.html`](mockups/redesign.html), screens A–F), chosen once per screen (`useIsDesktop`); the shared components inside (transcript, tool rows, composer, rows) are the desktop's. Every phone screen sits on `--canvas` (the page a step darker, under the palette's glow) with a `PhoneHeader`: 68px under the top safe area, 44px round buttons (`RoundButton`, on `--chip`) 16px from the edges, the title (`PhoneTitle`, the page's `<h1>`, 17px semibold) 4px past the back button.

- **Back** (`PhoneBackButton`): `history.back()` while the router can go back (`useCanGoBack`), so going back never grows the history; on the page the app opened on, a link to the screen's fallback (the inbox, or the conversation for the review and tree pages) that replaces the page's entry, so the fallback's own back doesn't return to it. The conversation, review, tree, sessions, folder, settings and placeholder screens have it.
- **Bottom sheets** (the session sheet, and the action sheets of `action-sheets.tsx` on phones): 24px top corners, a grabber that closes them, the bottom safe area, a plain scrim. While one is open it owns a history entry (`useSheetBack`): opening pushes the current location again, marked `sheet` in the history state, so Android's back gesture pops it and closes the sheet instead of leaving the page; closing it any other way pops the entry a tick later, unless another sheet opens meanwhile and takes the entry over (`replace`). A navigation pushed while a sheet's entry is on top (a sheet's action leaving the page, Fork returning to the conversation, New conversation once pi starts) takes that entry instead, or pops it when it goes to the same page (Review changes on the review page), through a history blocker installed only while such an entry is on top. A sheet's entry shares its page's scroll-restoration key (`scrollRestorationKey`), so opening and closing a sheet never restores an older scroll position. The review page's ⋮ also opens the session sheet; the tree page's Go here goes back to the conversation as its back button does. Opened from the review page's sheet, the tree page takes the sheet's entry above the review page, marked `aboveReview` in the history state: its back button and Go here then go back two entries (`useGoBack(fallback, depth)`), skipping the review page, and end on `/agents/$agentId`.

### Inbox

`InboxScreen` (`features/phone/inbox-screen.tsx`), the phone's `/`:

- **Header:** Search (`/sessions`) and New conversation (the project picker) on the left; Settings on the right. Under it the large title "Inbox" and one line, "••• 2 working · 1 needs you", the working dots in the accent and the second part in `status-input-text`, each part left out at zero and the line at both. Scrolled 48px, the large title has gone under the header and a compact "Inbox" shows in it, on a blurred backdrop.
- **Tiles:** All, Working, Needs you and Done, 2 × 2, 96px tall: a tinted icon disc, the label and the count of the rows under it (before filtering; Needs you's count in `status-input-text`). A tile filters the list to its rows; tapping the selected one returns to All. Selected: an accent-soft fill and a solid accent disc. `tileOf` maps the status vocabulary: Working → Working, Needs input and Failed → Needs you, Finished → Done; Idle and Closed only count under All.
- **List** (`buildInbox`, `features/phone/inbox-model.ts`; the filters, `tileOf` and `rowMeta` in `features/catalog/inbox-filter.ts`, shared with the desktop sidebar): the overview's rows (`overviewGroups`: every agent, exited included, and the sessions no agent holds). Each row is listed in one section, the first that applies: "Needs you", the rows needing input or failed; "Active", the other rows of live agents (not exited), across every group, each with its group's label; then the overview's groups in their order, pinned repos first, each with its remaining rows (exited agents and sessions), its checkouts' included. Every section lists its rows most recent first (`compareRecency`, the last prompt). Filters apply within each section; empty sections are left out. Section labels have a 14px icon on the rows' status column (Needs you's chat bubble, Active's lightning bolt, a pin on pinned repos, a folder otherwise) and their text on the titles' line; a repo's label ends in a `…` menu with New worktree and Remove worktree for each linked or missing checkout.
- **Rows** (`ConversationRowContent`, `components/conversation-row.tsx`): rounded group cards (`--panel`) with inset hairlines from the title column; two lines, at least 64px: the status in a 16px lead column (`StatusDot`: a pulsing accent dot for Working, an amber dot with a halo for Needs input, red for Failed, a green check for Finished, a hollow ring for Idle and Closed), the title (`conversationTitle`), and the meta line (`rowMeta`): "Waiting for you" in `status-input-text` or "Failed" in `status-error-text`, else the branch (`live.branches`) or the checkout's name; then " · " and the group's label under Needs you and Active; the relative time at its end. A live agent's row links to it; any other restarts or resumes it (`useOpenConversation`), off in a missing folder and while one opens.
- **Composer pill:** "Ask pi to build…" floating at the bottom over a fade, opening the project picker; the list scrolls under it.
- Older sessions are under Search; deleting a conversation is in its session sheet, or in `/sessions`.

### Phone conversation

`ConversationScreen` on phones (mockup screens B and C):

- **Header** (`PhoneConversationHeader`): back, the title over `repo · branch` (the layout repo's name, else the folder's, and `gitStatus.branch`), the working dots before them while the agent works, and ⋮. The title block and ⋮ open the session sheet. No tabs, pane toggle or new-conversation button.
- **Transcript** on a panel with 24px top corners under the header, its top 16px fading the content scrolling under it.
- **Composer dock** (`ComposerDock`): floating 12px above the bottom safe area, under a fade into the panel: the queued messages as one chip (`QueueDisplay chip`: the first message, how many more, Stop & edit), the extension widgets and the composer. The composer is a pill at rest (attach, a one-line textarea, the send slot), and the card while focus is in the dock, while the draft has text or attachments, or while pi reports no model (the model chip is in the card only). Focus leaving for nowhere (`relatedTarget` null: WebKit's tapped buttons take no focus) collapses it only a tick later, once the tap's click has landed on the card's button. A `ResizeObserver` writes the dock's height to `--dock-h` (`useDockHeight`), from which the transcript's bottom padding and the fade's height follow; a transcript at its bottom stays there as the dock grows.
- The composer's status (context and cost) is in the session sheet instead.

### Session sheet

`SessionSheet` (`features/phone/session-sheet.tsx`, mockup screen D), from the conversation's and the review page's ⋮:

- The title, then 13px meta lines with their glyph on the lead column: the status ("Working · 2m 13s" with the working dots while it works, else the agent's status word) and the connection indicator; `repo · branch` with a muted dot while the working tree is dirty; "42% of 200k" with the context meter (neutral, `status-error` from 80%) and the cost (`(sa $x)` with subagent spend), which opens the stats sheet; the extension `setStatus` chips.
- Actions in a grouped card, 48px rows, › on the ones that go to another page, from the list the desktop ⋮ menu shares (`useSessionMenuItems`, `features/conversation/session-menu-items.ts`): Review changes (the review page on Changes), Session tree, Fork, Rename, Compact (their action sheets), New conversation in this folder (`POST /api/agents { cwd }`, not in a container or missing folder), Settings, Delete conversation (the Delete confirmation, in `status-error-text`); then Stop run (`abort`, `useStopRun`) in its own card while the run is active.

## Live registry

`LiveRegistry` (`src/store/live-registry.ts`) is created once in `App`, started and stopped with it, and provided by context (`useLiveRegistry`, `useLive`). It owns the tab's only EventSource on `GET /api/stream` and every opened conversation store; routes own no connection. See [`05-desktop.md`](05-desktop.md), "Live registry".

```ts
interface LiveOverview {                     // Zustand; read by the sidebar, inbox, badge and share
  loaded: boolean;                           // false until the first baseline
  agents: Record<AgentId, AgentInfo>;        // every agent the server holds, exited included
  sessions: SessionSummary[];                // every session, most recently prompted first
  branches: Record<string, string>;          // cwd → branch
  sidebar: SidebarView;                      // pins, collapsed groups, pinned repos' main checkouts
  connection: "connecting" | "live" | "reconnecting" | "offline";
}

class LiveRegistry {
  live: StoreApi<LiveOverview>;
  start(): void;                             // listeners on, stream opened
  stop(): void;                              // stream closed; opened stores stay
  open(agentId: AgentId): ConversationStore; // idempotent: created and loaded on first call
  show(agentId: AgentId): () => void;        // marks the conversation on screen (not evicted), acks it
  drop(agentId: AgentId): void;              // forgets the store and marks it closed
  setSidebar(patch: SidebarPatch): Promise<void>; // applied at once, then PATCH /api/sidebar
  expand(paths: string[]): void;             // uncollapses those of `paths` that are collapsed
}
```

- **Opening.** The `/agents/$agentId` layout (`ConversationRoot`, keyed by agent id) calls `open` and `show` on mount, and `expand` with the agent's cwd and layout repo once the agent is known. `open` fetches `GET /snapshot`, hydrates, then reconnects the stream with every hydrated store at its `seq` in `open=`. One EventSource at a time: a reconnect detaches and closes the current one first. Opened stores keep streaming, so switching back costs nothing, until dropped or evicted: when a hydrate reconnects the stream, released stores beyond the 3 most recently used leave it, without being marked closed (`05-desktop.md`, "Eviction").
- **Refetch.** A `resync` frame, and an `agent_status` event turning the agent `ready`, refetch that store the same way. While its snapshot is in flight it ignores its frames and is left out of reconnect URLs.
- **Frames.** `event` → buffered, then that store's `applyBatch` once per animation frame (`05-desktop.md`, "Frames"); `baseline` / `agent` / `catalog` / `branch` / `sidebar` → `live`; `agent_closed`, a `baseline` without a hydrated store's agent, and a snapshot answering `agent_not_found` drop the store; a `baseline` giving a hydrated store's agent another `startedAt` refetches it (its event log may have restarted with the server, which restores agents under their ids). Every `catalog` frame invalidates the `sessions` and `projects` queries; the server sends one only when the streamed list changes (`05-desktop.md`, "Session watcher").
- **Attention.** Snapshots don't clear attention. The registry acks (`POST /ack`) only the conversation on screen: on `show`, on `visibilitychange` to visible, on window `focus`, and when an `agent` frame raises its attention while the page is visible and focused. The ack leaves `input` while a dialog or the trust prompt is pending, so the badge stays until it is answered.
- **Liveness.** EventSource reconnects by itself with `Last-Event-ID`. When it gives up (`CLOSED`), or a snapshot fetch fails, the registry retries with backoff (1, 2, 5, 10 s). On visible, window `focus` or `online`, a closed stream or one silent (no message, no `ping`) for 35 s is reopened. `offline` marks the connection offline.

## Conversation store

One vanilla Zustand store per opened agent, created by the registry:

```ts
type ConnectionState = "connecting" | "live" | "reconnecting" | "offline";

interface ConversationState {
  agentId: AgentId;
  agent: AgentInfo;
  state: RpcSessionState | null;
  transcript: Transcript;
  stats: SessionStats | null;
  gitStatus?: GitStatus | null;                    // absent until the agent first reads it
  live: LiveState;
  seq: number;                                     // last applied event, or the snapshot's
  hydrated: boolean;                               // a snapshot has been applied
  connection: ConnectionState;
  closed: boolean;                                 // the agent is gone
  hydrate(snapshot: Snapshot): void;
  apply(event: ServerEvent, seq: number): void;    // reduceLive + committed caches; seq ≤ current ignored
  applyBatch(events: SequencedEvent[], visit?: BatchVisitor): void; // the same in order, one update
  setConnection(connection: ConnectionState): void;
  markClosed(): void;
}
```

`connection` mirrors the stream's state, or `connecting` / `reconnecting` / `offline` while the store's own snapshot is loading or being retried. A closed store makes the route show "Conversation closed" with a New conversation button, plus Reopen (resume its session file) when the catalog still lists that session with its folder on disk.

Components subscribe with selectors (`useConversation(s => s.live.streaming)`), so token deltas only re-render the live turn.

The **active branch** is derived from `transcript`: walk `parentId` from `leafId` to the root, reverse. Memoized on `(entries.length, leafId)`.

## Conversation screen

```
desktop
┌ sidebar ┐┌ header: title · ••• Working · ▢ folder · ⎇ branch •      (Review 3) (⋮) ┐┌ review pane ┐
│         ││ transcript: the active branch as turns, the live turn last, !cmd runs   ││ Changes …    │
│         ││ ░ fade ░                                                                ││              │
│         ││ queue · widgets · status chips                                          ││              │
│         ││ ┌ composer ──────────────────────────────────────────────────────────┐  ││              │
│         ││ │ (+) 42% context ▬ · $0.42                     Opus 5 · High ⌄  (↑) │  ││              │
│         ││ └────────────────────────────────────────────────────────────────────┘  ││              │
└─────────┘└─────────────────────────────────────────────────────────────────────────┘└──────────────┘
```

- **Desktop header** (`DesktopConversationHeader`, `features/desktop/conversation-header.tsx`; mockup screen E): one 60px row, level with the review pane's, `titlebar`, `inert` while a scoped sheet covers the panel. The title (`<h1>`, `conversationTitle`: the session name, else its session's name or first prompt, else "New conversation") starts on the transcript column's left edge and truncates first. Then the run status (`runStatus` of `agentStatus` with the live run as Working, the rule the session sheet's status line follows): "Waiting for you" in `status-input-text` while the agent needs input, even mid-run, else the accent working dots and "Working" while it works, else "Failed" in `status-error-text` after a failed run; then folder · branch (the layout repo's name, else the folder's, and `gitStatus.branch`) with a muted dot while the working tree is dirty (never amber), the folder left out while the pane is open. At the right end the Review toggle, a chip "Review" with the changed files' count while the pane is open (its diff refetched on every git refresh meanwhile; closed, a muted dot while dirty), `brand-soft` while the pane is open (`aria-pressed`, `aria-controls="review-pane"`); and ⋮.
- **⋮ menu** (`SessionMenu`, `features/desktop/session-menu.tsx`): an anchored dropdown (`components/ui/dropdown-menu.tsx`) of the session sheet's actions (`useSessionMenuItems`): Review changes and Session tree (the review pane on Changes and on Tree), Fork, Rename, Compact (their action sheets; they need a ready agent), New conversation in this folder (not in a container or missing folder), Settings, then Delete conversation (destructive) set apart, then Stop run with its key, Esc, while the run is active.
- **Phone header:** "Phone conversation", below.

The transcript and the composer share one centred column, `mx-auto w-full max-w-[46rem]` with `px-4` below 1024px and `px-6` from 1024px. On desktop it sits in the main panel, which the review pane narrows; the composer dock (`DesktopComposerDock`, `features/desktop/composer-dock.tsx`) floats 16px above the panel's bottom over a fade into the panel, its height on `--dock-h` (`useDockHeight`) for the transcript's bottom padding and the fade (`dock-space`); it holds the queued messages, the extension widgets, the extension `setStatus` chips in a slim row above the composer, and the composer card. While the conversation is empty the dock sits in the middle of the panel and slides down once it starts. Dialogs render as bottom sheets over this screen: on phone, modal; on desktop, non-modal and scoped to the main panel (see Extension UI).

The transcript follows live output (`useStickToBottom`): it stays at the bottom while content grows until the user scrolls up, and every send returns it there, as does the leaf moving to another branch (the tree's Go here). On desktop, where the transcript's right margin holds it (a container query, so the open review pane hides it), a conversation outline lists the prompts, marks the one in view and scrolls to one on click, which stops following live as a scroll up does ([`09-ui-overhaul.md`](09-ui-overhaul.md), "Conversation outline").

### Transcript rendering

Specified in [`09-ui-overhaul.md`](09-ui-overhaul.md), "Transcript"; in short:

- **Turns.** `selectTurns` (`store/turns.ts`, memoized on the active branch) splits the active branch at each user message; entries before the first one form a turn without a user message. `TurnView` (`transcript/turn.tsx`) renders a turn as its user message, then its steps: non-empty assistant text blocks, thinking blocks, tool calls (each paired with its `toolResult` by `toolCallId` in `ToolCallSlot`), stop notices and the other entries below. Turns are 40px apart.
- **The live turn** is the last turn while a run is active, a message streams or a user message is pending: its steps continue with the streaming message's blocks and the orphan tool runs, and it ends with the live-status row. Only it subscribes to live state, so token deltas re-render only it. `!cmd` runs in flight render after the turns.
- **User message:** a full-column-width box (`--user-message` surface, no border, 10px radius, 15px prose) with clickable line and PR references and image thumbnails; a leading `<skill>` block (pi's expansion of `/skill:name args`) is a collapsed `/skill:name` row that expands to the skill's text, with ultraspawn's skill in the ultraspawn colour and icon; leading `<file>` blocks (attached text files) are collapsed rows that expand to the content, and leading `<pr>` blocks are PR cards ([`10-pr-review.md`](10-pr-review.md)). A pending message is at 70% opacity.
- **Assistant text:** bare 15px prose (Streamdown, with clickable line and PR references).
- **Rows.** `CollapsibleRow` (`components/collapsible-row.tsx`, on Radix Collapsible) is the only disclosure: a borderless 28px row (14px icon, label, and a tail with duration and chevron shown on hover, on focus and while open) whose body opens with a 150ms height animation. Tool calls are `ToolRow`s (Tool renderers, below).
- **Thinking:** a `Brain` row. Live: "Thinking" with a shimmer and, while collapsed, a one-line preview of the latest line. Done: "Thought for 12s" (from the block's `startedAt` / `endedAt`, else `live.thinkingMs`), "Thought" when the duration is unknown, "Thought (redacted)" without a body. The body is 13px muted text behind a left hairline.
- **Exploration groups** (Balanced and Compact): two or more consecutive `read`, `grep`, `find`, `ls`, `web_search`, `fetch_content`, `source_check` and `get_search_content` calls, with the thinking between them, fold into one row (`groupSteps`, `transcript/grouping.ts`): "Explored 3 files, 2 searches", or "Exploring · Reading foo.ts" with a shimmer while a child runs. A failed call stays its own row.
- **Density:** a persisted preference, `density` (`store/ui-prefs.ts`), chosen in Settings:
  - **Compact:** a finished turn folds its thinking, tool calls and intermediate text into one "Worked for 2m 14s" row, followed by the final text; a live turn shows only its streaming text and the live-status row.
  - **Balanced** (default): every step, exploration grouped, every row collapsed; running `bash` and fallback-renderer rows are expanded while they run.
  - **Detailed:** every step, no grouping, every row expanded, thinking included.
  - Toggling a row by hand holds until the density changes.
- **Live-status row:** the live turn's last line, a shimmering phrase for the current activity ("Thinking", "Reading foo.ts", "Running pnpm test", "Compacting context", "Retrying 2/3 · reason", "Working") and a faint timer counting from `live.run.startedAt`. Compact always shows it; Balanced and Detailed only while no row above it shimmers. A run error shows its red alert box under it.
- **Turn footer:** one 12px faint line under each finished turn with an assistant message: the duration (not in Compact), the cost (the turn's assistant usage plus its `spawn` spend) and Copy for the final text. Above it, a turn that changed files shows the changed-files card (`FilesCard`, [`09-ui-overhaul.md`](09-ui-overhaul.md), "Changed files"), whose file rows and Review changes open the Changes tab: the review pane on desktop (opening it, never closing it), `/agents/$agentId/diff` on phones.

| Entry / role | Rendering |
|---|---|
| `user` message | The user message box |
| `assistant` message | Its text, thinking and tool-call blocks as steps of the turn |
| `bashExecution` | Row: command, output (collapsed if long), exit code; muted when `excludeFromContext` (`!!`) |
| `custom` message (`display: true`) | Markdown of `content`; known `customType`s from pi-web-access / pi-mcp-adapter get small cards; others generic |
| `compactionSummary` / `compaction` | Divider "Context compacted (N tokens)", expandable summary |
| `branchSummary` | Divider "Branch summary", expandable |
| `model_change`, `thinking_level_change` | Inline muted marker |
| `label` | Badge on the target entry's first step |
| `custom` entries (extension state), `session_info`, `usage` | Not shown |

Assistant errors (`stopReason: error`) show the error message as a stop step; `aborted` shows "Stopped".

**Line references.** `@path:N`, `@path:N-M`, `@"quoted path":N` and the version-named `@<sha>:./path:N` (syntax in [`07-code-review.md`](07-code-review.md), "References"; parsed by `findCodeRefs` from `@pi-code/protocol`) render clickable in the `link` colour: plain `text-link` text in user messages (`RefText`, inline code included), and mono `text-link` chips on `bg-link/12` in assistant text blocks (the `rehypeRefs` plugin, skipping code blocks and links). The pi-code extension asks the model to write them. A click or Enter opens the Files tab at those lines (`useOpenReference`): the pane on desktop, the review page on phone; a version-named reference opens the file as committed in that version, with an `@<sha>` chip beside the path.

Markdown is untrusted (model output, fetched pages, extension messages), so it never loads remote resources on its own: `https:` images render as a placeholder (alt text + host) that loads the image on tap, inline `data:image/…` images render directly, and other image URLs never load. Raw HTML goes through Streamdown's sanitizer with `<picture>` / `<source>` removed, so `<img>` is the only resource-loading element left. Links rendered from tool or extension data are links only for `http(s)://` URLs (opened with `rel="noopener noreferrer"`), plain text otherwise.

### Tool renderers

A registry keyed by `toolName` (`tools/registry.ts`). Each renderer receives `ToolRendererProps` (`{ args, argsText, status, partialResult, result: { content, details }, isError, expanded, curatorUrl, durationMs, startedAt, … }`) and describes its row through `label()`; `Body` is the expanded content:

```ts
interface ToolRenderer {
  label(props: ToolRendererProps): ToolLabel; // { icon, verb, target?: { kind: "path" | "code" | "text"; text }, meta? }
  Body: ComponentType<ToolRendererProps>;
  expandWhileRunning?: boolean;               // Balanced: expanded while running (bash, the fallback)
}
```

`ToolRow` (`tools/tool-row.tsx`) renders every call, nested subagent calls included, as one line: `[icon] Verb target meta … 1.2s ›`. The verb is present tense with a shimmer while the call runs or streams, past tense when done, and on failure a red "… failed" next to a `CircleAlert` icon, with the error's first line appended to the meta. A path target is its basename followed by its faint directory; commands and patterns are mono. The tail shows the committed result's `durationMs`, the live run's, or the time elapsed since it started. The body sits on a borderless card, and whether it starts open follows the density; a collapsed call with a curator URL shows its Review button under the row. Icons, verbs, targets and meta per tool are in [`09-ui-overhaul.md`](09-ui-overhaul.md), "Tool rows".

| Tool | Row (done) | Body |
|---|---|---|
| `read` | Read path `:a-b` | highlighted content |
| `bash` | Ran command, `exit N` when non-zero | output (streams from `partialResult`) |
| `edit` | Edited path `+n −m` | `details.patch` in a selectable diff viewer (line numbers insert references) |
| `write` | Wrote path · N lines | content (new files as an all-added, selectable diff) |
| `grep` / `find` / `ls` | Searched /pattern/ · N matches; Found pattern · N files; Listed dir · N entries | result list |
| `spawn` | Ran N agents · progress | progress widget from `SubagentDetails`: per-agent cards (agent, task, status, duration, usage), markdown output, nested tool calls as body-less `ToolRow`s |
| `web_search` / `source_check` | Searched web "query" · N sources; Checked claim · N sources | results with links, summary; **Review in curator** button when a `curator` event exists for the call |
| `fetch_content` / `get_search_content` | Fetched title or URL; Got content | extracted content (markdown) |
| `mcp` and MCP namespace tools | Called server · tool | arguments, result content |
| anything else | tool name, first string argument | arguments (JSON), text result |

### Composer

Specified in [`09-ui-overhaul.md`](09-ui-overhaul.md), "Composer".

```
┌ composer ─────────────────────────────────────────────────────────┐
│ attachments                                                       │
│ textarea (15px, auto-growing)                                     │
│ (+) 42% context ▬ · $0.42    Opus 5 · High ⌄   Queue  (■)  (↑)    │
└───────────────────────────────────────────────────────────────────┘
```

- **Box:** a card with a strong hairline and 16px corners; focused, its border takes the ring colour with a 3px halo. Attachments, the textarea and a footer row sit inside it.
- **Footer:** "Attach file" (a round `+` button) on the left; on desktop the composer status after it (context and cost, Composer status), pushing the model picker right. On the right the model picker, then, idle, Send (round, solid foreground, `ArrowUp`). While running: Queue (a small outlined text button), Stop (round, raised surface, a square icon) and Steer (round, solid foreground); Stop is always there, Queue and Steer only while the draft has text or attachments.
- **Model picker** (`ModelPicker`, `model-picker.tsx`): one button reading "{model} · {level}" ("Opus 5 · High"; "No thinking" for `off`; the name alone for models without `reasoning`), 13px muted with a chevron, disabled until pi is ready. It leads with an icon: sparkles on desktop, where the composer status shows the context; on phone the context ring (`ContextRing`, `context-meter.tsx`: an arc from 12 o'clock filled to `stats.contextUsage.percent` in the context meter's colors, the track alone while unknown), its accessible label ending in the context ("…, 42% context used"). On desktop it opens a 300px popover: a searchable cmdk list of `get_available_models` grouped by provider, the current model checked (choosing one sends `set_model` and closes), and for reasoning models a "Thinking" segmented control of `get_available_thinking_levels` (choosing a level sends `set_thinking_level` and keeps it open). On phone it opens the model sheet, which shows the same control at its bottom for reasoning models.
- Text, caret and attachments live in the draft store (`store/drafts.ts`), one draft per conversation, so they survive navigation (tree, review page, other conversations). Text and caret are also persisted (`pi-code:drafts`), so they survive a reload; attachments don't. Sending clears the draft; a failed send restores it only into a still-empty draft.
- `ComposerInput` lays the textarea over a mirror that colours line references and PR references (`#<number>`) in `text-link`. A deletion that touches a reference without covering it removes the whole reference; typing inside one turns it plain. References selected in a diff or the file viewer are inserted at the saved caret (`insertReference`) and focus the composer ([`07-code-review.md`](07-code-review.md), "Composer").
- Enter/Send: idle → `prompt`. While running, two actions: **Steer** (`streamingBehavior: "steer"`) and **Queue** (`"followUp"`). **Stop** → `abort`. **Stop & edit** → `clear_queue` then `abort`, restoring queued text into the composer.
- Keys: Enter sends (steers while running), Alt+Enter queues, Shift+Enter is a newline; on touch devices Enter is a newline.
- Queue display (from `live.queue`) above the composer, with **Stop & edit** after the queued messages while the queue is non-empty.
- A message naming PRs (`#<number>`) goes as typed; once it is sent, the composer opens their tabs, and on desktop the review pane on the last one opened ([`10-pr-review.md`](10-pr-review.md), "Sending a message naming PRs").
- `!cmd` → `bash`; `!!cmd` → `bash { excludeFromContext: true }`.
- File attach (any file type), from the `+` button, a drop or a paste. Files dropped anywhere on the conversation column (on desktop the main panel: header, transcript, composer area; not the review pane) are attached while the composer takes input, with a dashed "Drop files to attach" overlay over the column while they're dragged; drags without files (selected text, links) are left alone, and a file dropped anywhere else in the app is ignored rather than opened by the browser. Files pasted into the textarea are attached, unless the clipboard also holds both `text/plain` and `text/html`: rich text copied from Word, Excel, Pages or Notes carries an image of itself, and pastes as text. Images are sent as `prompt.images` and rejected with a toast when the current model's `input` lacks `"image"` (attached images are dropped when the model changes to one without it). Other files are read as UTF-8 text (max 512 KB each; binary — a NUL byte or invalid UTF-8 — and empty files are rejected with a toast) and prepended to `message` as `<file name="…" length="…">\n…\n</file>\n` blocks (pi's CLI convention for `@file` arguments, plus a content length; see the API contract). A `/skill:name args` command stays first (`/skill:name <file blocks>args`), since pi expands a skill only at the start of the message; pi then sends the files and args after the skill's `<skill>` block. Images over 2048 px on the long side, over 1.5 MB, or in formats other than PNG / JPEG / GIF / WebP are redrawn on a canvas (max 2048 px) and sent as JPEG (quality 0.85); anything still over 5 MB is rejected with a toast. A prompt whose request body exceeds the 25 MB `/rpc` limit (`RPC_BODY_LIMIT`) isn't sent: a toast gives its size, and the draft keeps its text and attachments.
- `set_editor_text` UI requests, fork and share replace the draft text.
- Slash autocomplete: built-in commands implemented by the client (below) + `get_commands` (extension, skill, template), excluding pi-code's own extension commands. A built-in wins over a `get_commands` item of the same name: the menu lists it once, as the built-in, and typing it runs the built-in, so such an extension command, skill or template (a user's own `diff` template, say) can't be run from the web client; the pi TUI still runs it.

Built-in commands:

| Command | Action |
|---|---|
| `/new` | `new_session` |
| `/resume` | session list for this project |
| `/name <name>` | `set_session_name` |
| `/model [provider/id]` | model sheet / `set_model` |
| `/thinking [level]` | thinking sheet / `set_thinking_level` |
| `/compact [instructions]` | `compact` |
| `/tree` | the review pane's Tree tab (desktop); tree screen (phone) |
| `/fork` | picker from `get_fork_messages` → `fork` |
| `/clone` | `clone` |
| `/session` | stats sheet (`get_session_stats`) |
| `/copy` | copy last assistant text |
| `/diff` | toggle the review pane on Changes (desktop); review page (phone) |
| `/settings`, `/login`, `/logout`, `/trust`, `/export`, `/share`, `/import`, `/reload`, `/scoped-models`, `/hotkeys`, `/quit` … | "Use the TUI for this" |

### Extension UI

| Request | Rendering |
|---|---|
| `select` | Bottom sheet (a centred card on desktop), option list; × and Escape cancel |
| `confirm` | Bottom sheet (a centred card on desktop), message + Yes/No |
| `input` | Bottom sheet (a centred card on desktop), text field |
| `editor` | Full-screen textarea (full column height on desktop), prefilled |
| `notify` | Toast (info / warning / error) |
| `setStatus` | Chip in a slim row above the desktop composer; in the phone's session sheet |
| `setWidget` | Monospace block above/below the composer |
| `setTitle` | `document.title` |
| `set_editor_text` | Composer text |

Dialog titles and messages are rendered with URLs linkified and a copy button next to each URL — this is the copy-paste flow for MCP OAuth (open the URL, approve, paste the redirect URL back into the input). Dialogs with `expiresAt` show a countdown; at 0 the dialog stays until the server's `ui_resolved` (the device clock may be skewed). An agent with `status: "awaiting_trust"` shows a trust sheet (project path, what trusting loads) answered with `POST /trust`.

On phone, dialogs and the trust sheet are modal bottom sheets; outside taps don't cancel them. On desktop they are non-modal sheets portalled into the conversation column (all but the `editor` dialog centred in it as a card, `sheetCenteredOnDesktop`) (`container` prop) with a `ScopedOverlay` dimming only that column, so the sidebar stays usable: outside clicks and Escape pressed outside the sheet don't answer, and Tab can leave the sheet (`SheetContent loopFocus={false}`), skipping the covered column, which is `inert` while it's open. A dialog's Escape (inside it), Cancel and × answer `cancelled`; the trust sheet answers only through its buttons. User-initiated action sheets (rename, model, thinking, stats) stay page-modal. See [`05-desktop.md`](05-desktop.md), "Layout".

### Composer status (desktop)

On desktop the composer card's footer reads `[+] 42% context ▬ · $0.42 … model chip, Send / Stop` (`ComposerStatus`, `features/desktop/composer-status.tsx`; mockup `.status`): after Attach, the context percentage (`stats.contextUsage.percent`, "Context ?" while unknown) with the context meter (40px; `muted-foreground`, `status-error` from 80%), then the cost with `(sa $x)` once the conversation has a `spawn` call: the summed `usage.cost` of its results' details, from committed tool results on all branches (like the session cost) plus uncommitted calls in `live.tools`. It opens the stats sheet and stays visible while the run is active; it keeps its width as the row narrows, the model chip after it truncating first. The branch is in the header, the extension chips above the composer. Phones show the same in the session sheet.

## Tree screen

`TreeView` (`features/tree/tree-view.tsx`) is the body of both the phone's `/agents/$agentId/tree` page (`TreeScreen`, under the phone header with its back button and "Session tree" title) and the desktop review pane's Tree tab (no header of its own). It shows the store's transcript (all branches) and labels as a compact git-graph-style tree of user and assistant entries (tool traffic collapsed) plus compaction and branch-summary markers (the summary's text):

- **Gutter.** A linear chain stays in one column; each branch point's branches start one column to the right, joined by `├` / `└` elbows (several roots hang off a virtual root, the first with a `┌`), with a vertical guide wherever an enclosing branch continues below. Depth is uncapped; preview text truncates instead. A node dot marks each row: filled on the path to the current leaf, hollow off it (those rows are muted too), ringed on the current row, which also gets a "current" badge and a tinted background.
- **Rows.** One line each: kind icon, one-line preview (full preview in the tooltip), label badge, a `+N` badge on collapsed branch points, and the relative time. Branch points have a chevron to collapse or expand their branches, in a slot every row keeps so text lines up by depth; the collapsed set is kept per conversation in the review store for the tab's lifetime (not persisted), so it survives switching tabs.
- **Actions.** The selected row, and the hovered or focused one where hovering exists, shows icon buttons in place of its time, in a slot as wide as either, so the row never changes height or text width:
  - **Go here** → `POST /tree/navigate` with a "summarize the branch you're leaving?" choice (and optional instructions), confirmed in a centered dialog on desktop and a bottom sheet on phones. Not offered on the current row. While the request runs, the dialog can't be dismissed and its confirm button reads "Moving…" or, with a summary, "Summarizing…", with a muted "this can take a while" line above the buttons. On success it waits until the store has applied the response's `seq` (at most 1.5 s, in case the stream stalls), then closes and returns to the conversation, already on the new branch (unless the tree screen was left meanwhile).
  - **Fork from here** (user messages) → `fork`.
- **Keyboard.** The list is an ARIA tree with a single tab stop on the selected row (the current row, or its nearest visible ancestor when a collapse hides it, at first and again whenever the selected row disappears; focus follows it there if it was on the row that disappeared). Up / Down, Home / End move; Right expands a collapsed branch point, else moves down; Left collapses an expanded branch point, else moves to the parent branch point; Enter opens Go here.
- **Scrolling.** On open the current row (or that ancestor) is scrolled to the middle of the view. The view isn't virtualized: rows use `content-visibility: auto` with a fixed intrinsic height so offscreen rows skip layout and paint. Entry previews are computed once per entry and bounded to a short single line, and labels keep their identity across appends that don't change them, so a new entry doesn't redo the whole tree's work and only changed rows re-render.

Actions are disabled while a run is active, with a notice sticking to the top of the scroll area. Both actions end on `/agents/$agentId`: from the page they return to the conversation (skipping the review page when the page was opened from its session sheet, Phone shell); in the pane, already there, the pane stays open on Tree.

## Review panel

Specified in [`07-code-review.md`](07-code-review.md). `ReviewPanel` has one list of tabs, a segmented control in both hosts (`SEGMENTED_TABS`), the text size, Refresh (Changes, Files and PR tabs) and the active tab, and renders as the desktop pane (`ReviewPane`: a panel `--pane-width` wide beside the main one, its 60px header holding the tabs, the text size, Refresh and Close; Changes, Files, Tree) or as the phone's `/agents/$agentId/diff` page (Changes, Files); both end the tabs with a tab per open PR. On the phone page (mockup screen F) the phone header comes first: back to the conversation, "Changes" over the Changes tab's `+n −m`, and ⋮ for the session sheet; the tabs follow as a segmented control with the text size and Refresh beside it, and the view sits on a panel with rounded top corners:

- **Changes** (disabled outside a git repository, where Files shows in its place): `GET /git/diff` in uncommitted or branch mode (base from `GET /git/branches`, compared as `origin/<base>` when it exists, optional uncommitted changes; a Fetch button runs `POST /git/fetch` on demand and refreshes the diff and branches). File list with status and `+/−` counts; expanding a file shows its patch in a selectable diff viewer. Handles `binary`, `tooLarge`, `not_a_git_repo` and branch-mode errors.
- **Files**: fuzzy search (`GET /files?q=`) and a file viewer (`GET /files/content`) with selectable lines.
- **Tree** (pane only): the tree view (Tree screen).
- **`#N`** (one per open PR, [`10-pr-review.md`](10-pr-review.md), "PR tab"): the PR's header, title, description and pinned diff; its close button closes the PR.
- Selecting lines inserts a reference into the composer: on desktop on mouse release, on phone through the Add to chat bar, which goes back to the conversation as the back button does.
- Every `git_status` event and snapshot hydration invalidates the agent's review queries, so the diff and open file refresh after each turn.

`DiffViewer` renders unified diffs at every width.

## PWA

**Manifest:** name "pi-code" ("pi-code - M3" with short name "M3" when built with `PI_CODE_INSTANCE=M3`; the page title, the Apple home-screen title and the Home heading follow), icons drawn at build time by `scripts/app-icons.ts` in the `PI_CODE_ICON` variant (`dark` or `light` tile), standalone display with a `window-controls-overlay` display override, theme colors, a `focus-existing` launch handler (launching focuses the open window and `useLaunchQueue` routes it in-app to the launch URL), a "New conversation" shortcut (`/?new=1`: `/` opens the project picker and strips the param), and

```json
"share_target": { "action": "/share", "method": "GET", "params": { "title": "title", "text": "text", "url": "url" } }
```

**Title bar colour:** the manifest's `theme_color` and `index.html`'s `theme-color` meta are a static dark grey, which the window shows until the app starts. From then on `lib/theme-color.ts` (started in `main.tsx`) keeps the meta on `--surface-chrome` (the shells' backdrop, `--canvas`, beside which the window controls sit), converted to hex, re-reading it whenever `.dark` or `data-palette` on `<html>` changes. After the first contentful paint it clears the meta for a frame and sets it again: Chromium drops changes made before a page's first paint and then sends the colour only if it differs from the last one sent, so after a reload the title bar would keep the static colour. Browsers that tint the title bar from the meta follow the theme and palette live.

**Window Controls Overlay** (the installed app with its title bar hidden): the rows at the top of the window carry `titlebar` (`src/index.css`, `@media (display-mode: window-controls-overlay)`): the sidebar's search button row, every panel's 60px header (the conversation's, the review pane's, `PanelHeader`'s), the collapsed strip's top and the 8px gap above the panels. They drag the window (`app-region: drag`, their links, buttons, inputs and tabs `no-drag`) and pad clear of the window controls where they reach them, keeping their own height. A row's distance from the window's edges comes from `--titlebar-left` / `--titlebar-right` (set by the shell beside the sidebar, by the sidebar, and by the main panel and the review pane beside each other), its usual padding from `--titlebar-pad-left` / `--titlebar-pad-right`. The strip's toggle sits below the title bar area. Outside the overlay nothing changes.

**Service worker** (`src/sw.ts`, injectManifest):

- Precaches the app shell; API requests always go to the network.
- A new version waits until "A new version of pi-code is available." (a toast with Reload) is acted on (`features/pwa/register-sw.ts`). Besides the browser's checks on navigation, the app checks for one whenever its window gains focus or becomes visible, so a tab or installed app left open sees a deploy when the user comes back to it, and when the live stream comes back after being lost (`checkForUpdate`, called by the live registry), since the server may have restarted to serve a new build. Open conversations (same agent ids) and drafts' text survive both the server restart and the reload.
- Leaves Shiki's chunks, the diff viewer's chunk and the non-Latin font subsets out of the precache (`src/sw/lazy-assets.ts`) and caches them on first use (cache-first, keeping the 200 most recently used), so they work offline once loaded.
- `push`: parse `PushPayload`; `navigator.setAppBadge(badge)` (or `clearAppBadge` at 0); if a pi-code window is focused, don't show a notification; else `showNotification(title, { body, tag: agentId, renotify: true, data: { url }, icon, badge })`; `badge` is `icons/badge-96.png`, the glyph in white on transparent, as Android draws it from its alpha alone (an opaque image shows as a white square); without `icon` on macOS, which shows it as an attachment next to the app icon (pi-code's own with the browser's notification attribution).
- `notificationclick`: focus an existing window and navigate it to `url`, else `openWindow(url)`.

While the app is visible and the stream is live, `useBadgeSync` keeps the badge equal to the agents in `live` needing attention, minus the one on screen.

**Notifications setup:** `/settings` has an "Enable notifications" button (permission must come from a user gesture) → `pushManager.subscribe` with the VAPID key → `POST /api/push/subscriptions`. The same flow works in desktop Chromium browsers (Chrome, Edge), which covers desktop notifications.

**Share target:** `/share` shows "Send to…" with open agents (from `live`), recent sessions and "New conversation in…". Choosing one navigates to the conversation with the composer prefilled with `title`, `text` and `url`.

**Offline:** app shell only; a banner shows when the server is unreachable.
