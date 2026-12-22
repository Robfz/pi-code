# Desktop and concurrent conversations

Comfortable desktop use with several conversations running at once: a sidebar of every conversation, one multiplexed event stream per browser tab, and a desktop shell of panels. Decisions and rationale: [`../../maps/2026-09-30-desktop.md`](../../maps/2026-09-30-desktop.md); ordering, collapse and pins: [`../../2026-10-10-side-panel.md`](../../2026-10-10-side-panel.md). Where this document overlaps `01`–`03`, it takes precedence; the look and feel (status vocabulary, transcript column, tokens) is specified in [`09-ui-overhaul.md`](09-ui-overhaul.md), which takes precedence over this one.

Desktop clients are the Mac and other laptops, in a browser tab over the tailnet URL (HTTP/2). One tab holds every conversation; phones use the same stream and keep their screens.

A **live** agent is one whose pi process is running (`starting`, `awaiting_trust`, `ready`). The server's registry (`manager.list()`) also keeps **exited** agents, whose pi died unexpectedly, until they are reopened (which restarts pi), closed or swept idle; they are not live.

## Live stream — `GET /api/stream`

One `text/event-stream` per tab. It carries agent status, the session catalog and the sidebar state for everyone, plus the full event stream of every conversation **opened** in this tab. There is no per-agent event endpoint.

### Request and resume

```
GET /api/stream?open=<agentId>:<seq>,<agentId>:<seq>
```

- `open` lists the tab's opened conversations, each with the last `seq` the client holds. Absent or empty: status and catalog only (the phone inbox). Agent ids are base64url, so `:` and `,` never occur in them. Pairs without `:` or without an id, and unknown agent ids, are ignored; the client sees the agent's absence in the baseline. A pair whose seq isn't a non-negative integer resyncs (below).
- `Last-Event-ID` carries the same `agentId:seq,…` format. The query decides which agents are streamed; for each, a cursor from `Last-Event-ID` wins over the query's. EventSource reconnects reuse the URL, so the header holds the fresher cursors; a client-initiated reconnect opens a new EventSource with no header and fresh query cursors.
- Per agent, with `oldest` the oldest `seq` in its ring buffer, the cursor replays when `oldest − 1 ≤ seq ≤` the log's `seq`; a caught-up cursor replays nothing. Otherwise (dropped, ahead of the log, not a non-negative integer) that agent gets `resync` and streams live from the log's current `seq`. The other agents are unaffected.

### Framing

Every frame is a default (`message`) event with `data: <StreamFrame JSON>` and `id: <cursor list>`: the connection's current `agentId:seq` pair for every streamed agent whose position is established, in `open` order, updated as each frame is queued, so whatever frame came last is a complete resume point. A resyncing agent joins the list with its `resync` frame (so a reconnect before that frame resyncs it again), and a closed agent leaves it. `retry: 2000`. Every 15 s a named `ping` event (`event: ping`, `data: {}`, no `id:`).

```ts
/** `agentId:seq` pairs joined by `,` — the `open` query value and every SSE `id:`. */
type CursorList = string;

type StreamFrame =
  | { type: "baseline"; agents: AgentInfo[]; sessions: StreamedSession[]; branches: Record<string, string>; sidebar: SidebarView; prs: PrAttachments }
  | { type: "event"; agentId: AgentId; seq: number; event: ServerEvent } // opened agents only
  | { type: "resync"; agentId: AgentId }                  // refetch that agent's snapshot
  | { type: "agent"; agent: AgentInfo }                   // any agent's info changed (or a new agent)
  | { type: "agent_closed"; agentId: AgentId }
  | { type: "catalog"; sessions: StreamedSession[] }      // every session, replaces the previous list
  | { type: "branch"; cwd: string; branch: string | null } // null: the folder is no longer tracked
  | { type: "sidebar"; sidebar: SidebarView }             // pins, collapsed groups and pinned mains, replaces the previous state
  | { type: "prs"; prs: PrAttachments };                  // open PRs by session file (10-pr-review.md), replaces the previous ones
```

- `ServerEvent` is the union from `02-api-contract.md` without `resync`, which exists only as a frame. `AgentInfo` is unchanged.
- `baseline.sessions` and `catalog.sessions` hold every session, most recently prompted first (see Ordering), as `StreamedSession = Omit<SessionSummary, "ownedBy" | "updatedAt">`: `ownedBy` would go stale (clients match agents by `sessionFile`), and `updatedAt` moves on every write, so with it a turn would send a `catalog` frame on every rescan for nothing a client shows. `baseline.branches` maps cwd → branch for folders with a live agent inside a git work tree. `baseline.sidebar` is the sidebar state (see Sidebar state). `baseline.prs` maps session file → its conversation's open PRs, in tab order ([`10-pr-review.md`](10-pr-review.md)).
- `event.seq` duplicates the agent's pair in `id:` so the client never parses ids.

### Connection sequence

1. The server awaits the hub (ready after the startup scan, see Session watcher, and the sidebar state load).
2. In one synchronous block (publishing is synchronous, so nothing falls between replay and subscription): build the baseline from `manager.list()`, the session list, the branch map and the sidebar state; for each opened agent, replay from its cursor or mark it for `resync`; subscribe to every opened agent's `EventLog`, to the manager's `agent` / `closed` events, and to catalog, branch and sidebar changes.
3. Write `retry`, the `baseline`, then per opened agent (in `open` order) either its replayed `event` frames or its `resync`, each as its own write, then live frames from the connection's queue as they come.

A connection with 20,000 live frames queued is ended, which bounds memory for a stalled socket (replay isn't counted). EventSource reconnects with `Last-Event-ID` and replays or resyncs per agent. When an opened agent's log closes, its events stop; `agent_closed` tells the client.

## Server

### StreamHub

`http/stream.ts` holds the route and the per-connection writer (a frame queue drained to the socket, with pings); `live/stream-hub.ts` owns the shared inputs and turns them into frames:

| Source | Frames |
|---|---|
| Opened agents' `EventLog`s | `event`, `resync` |
| `AgentManager` `agent` event (any `AgentInfo` change) | `agent` |
| `AgentManager` `closed` event | `agent_closed` |
| Session watcher, hourly tick | `catalog` |
| Folder branches | `branch` |
| Sidebar state (`PATCH /api/sidebar`, pruning) | `sidebar` |

Every `AgentInfo` change reaches the manager's `agent` event: `publishStatus` reports status and attention, and `AgentPipeline.publish` reports `isStreaming`, `sessionName`, `sessionFile` and `sessionId` whenever an event (`state`, `transcript_reset`, pi events) makes them differ from the last reported info. The hub keeps the current session list, branch map and sidebar state in memory, so a baseline is built without I/O.

### Idle sweep

An agent's **activity** is the later of its `startedAt` and its session's `updatedAt` (the last entry's timestamp, written on human and agent turns alike), read from `SessionCatalog`'s cached summaries. `startedAt` is set whenever pi is spawned, restarts included, so reopening an exited agent starts a fresh 7-day clock, and so does a server restart for every agent it restores. An hourly tick closes, through `AgentManager.close` (the `DELETE /api/agents/:id` path), every agent whose activity is at least 7 days old and that isn't streaming, exited agents included; close errors (e.g. `agent_not_found` after a concurrent `DELETE`) are ignored. The 7 days are `IDLE_AFTER_MS` in `agents/idle-sweep.ts`. The same tick refreshes the catalog, which keeps `catalog` frames coming when the session watcher is off. Closing stops pi only: the session stays listed.

### Session watcher

`catalog/watcher.ts` runs `fs.watch(<agentDir>/sessions, { recursive: true })` (FSEvents on macOS), which also sees sessions written by the TUI. Every event that can affect the listing (a project dir created or deleted, a `.jsonl` file in one written or deleted; not subagent files deeper down) schedules a rescan through a trailing throttle with a 500 ms maximum wait, so continuous writes still produce one every 500 ms. One rescan runs at a time; requests made during it share one follow-up rescan. The rescan calls `SessionCatalog.invalidate()`, rescans (unchanged files come from the per-file cache, grown ones have only their appended bytes parsed), and hands every session to the hub, which broadcasts `catalog` when the streamed list differs from the current one: a session added or deleted, a rename, a first message, a new prompt, a layout or `missing` change. Agent output alone changes only `updatedAt`, which the stream leaves out, so it sends nothing. The same routine produces the first list at startup. Each rescan also prunes the sidebar state (see Sidebar state). A missing sessions dir logs a warning and leaves the watcher off.

### Folder branches

`git/branches.ts` tracks the branch of each cwd that has at least one live agent, reading git's files directly instead of spawning `git`:

1. **Resolve the git dir once**, when the cwd gains its first live agent: walk up to the first `.git`. A directory is the git dir; a file (worktrees, submodules) holds `gitdir: <path>`, relative to the file's directory. No `.git` → no branch, no watch.
2. **Read `<gitDir>/HEAD`:** `ref: <ref>` → `<ref>` without `refs/heads/`; a bare commit id (detached HEAD) → its first 7 characters.
3. **Watch** `<gitDir>` non-recursively, since a directory watch survives git replacing `HEAD` by rename. Every event re-reads `HEAD`; a changed value → `branch` frame.
4. When the cwd has no live agent left, the watch stops and, if a branch had been reported, `branch { branch: null }` goes out.

Per-conversation `git_status` (branch + dirty, the conversation header) comes from `git` as described in `01-server.md`.

### Ordering

The only interaction that moves a conversation is a user prompt, from pi-code or the TUI: opening, resuming or restarting a conversation, agent output and acks move nothing. Every listing sorts the same way:

- **Items:** prompted first, by their last prompt, newest first; then the never-prompted, newest created first. The time shown on a row is the one it sorts by.
- **Groups** follow their first item, so groups with a prompt come before those without; within a repo group, the main checkout comes first, then the other checkouts by their first item.

`SessionSummary.lastPromptAt` is the timestamp of the last `message` entry with role `user`, found in the same parse as `updatedAt` by scanning the file from the end. `ProjectSummary` carries the latest `lastPromptAt` and `createdAt` of its sessions. Server and clients share the rule (`recencyOf` and `compareRecency`, `@pi-code/protocol`): the server sorts `GET /api/sessions`, `GET /api/projects` and the stream's session list with it, clients their groupings; an unparsable time counts as 0. An agent takes its session's recency; one whose session file isn't listed yet (no prompt) counts as created at its `startedAt`.

### Sidebar state

Pins and collapsed groups live on the server, shared by every client: `SidebarStateStore` (`store/sidebar-state.ts`) keeps `{ pinned: string[]; collapsed: string[] }` in memory and in `<dataDir>/sidebar.json` (atomic writes, `0600`). `pinned` holds layout repos (`RepoLayout.repo` paths); `collapsed` holds folder cwds, repo paths and linked worktree cwds.

- `PATCH /api/sidebar` (`http/sidebar-routes.ts`) sets flags path by path (`{ pinned?: Record<path, boolean>; collapsed?: Record<path, boolean> }`), so concurrent changes from two devices to different paths both stick, and a repeated request changes nothing. It answers the resulting state. Patches apply one at a time, in arrival order.
- An entry whose directory no longer exists is dropped: at load, on every catalog refresh, and a patch doesn't add one. This forgets removed worktrees, deleted folders and missing worktrees instead of keeping state for a path that may reappear. A folder left without conversations keeps its entry.
- Every change goes to every stream as a `sidebar` frame; the baseline carries the current state.
- What the server sends (`sidebar` frames, `baseline.sidebar`, the `PATCH` answer) is a `SidebarView`: the state plus `mains`, each pinned repo's main checkout keyed by repo folder (`RepoLayout.repo`), resolved by `sidebarView` (`mainOf`) as it sends it. A pinned path that no longer resolves has no entry. The client keeps `mains` across its own changes (`applySidebarPatch` keeps the rest of the object); until the next `sidebar` frame, a newly pinned repo takes its main checkout from its rows' `layout.main`.

### Catalog endpoint

`GET /api/sessions?cwd=&q=` — `q` (optional) is a case-insensitive substring match against the session's `cwd` path and `name`. It covers all sessions.

`GET /api/agents/:id/snapshot` has no side effects. `POST /ack` (see Live registry) clears `finished` and `failed`, and `input` only when no dialog or trust prompt is pending; `input` also clears when the last pending dialog is answered or times out, the trust prompt is answered, or pi exits.

## Web client

### Live registry

A long-lived `LiveRegistry` (`src/store/live-registry.ts`), created once in `App` and provided by context, owns the tab's single stream and every opened conversation store. Routes own no connection. Its injectable dependencies are `fetchSnapshot`, `ack`, `patchSidebar`, `document` and `window`; it constructs streams with the global `EventSource`, which tests replace with a fake.

```ts
interface LiveOverview {                     // Zustand, read by sidebar, inbox, badge, share
  loaded: boolean;                           // false until the first baseline
  agents: Record<AgentId, AgentInfo>;
  sessions: SessionSummary[];                // every session
  branches: Record<string, string>;
  sidebar: SidebarView;
  connection: "connecting" | "live" | "reconnecting" | "offline";
}

interface LiveRegistry {
  live: StoreApi<LiveOverview>;
  start(): void;                             // App mount: listeners on, stream opened
  stop(): void;                              // App unmount: stream closed, opened stores kept
  open(agentId: AgentId): ConversationStore; // idempotent; the route calls it on mount
  show(agentId: AgentId): () => void;        // the route's conversation is on screen; acks it
  drop(agentId: AgentId): void;              // on agent_closed, or after DELETE
  setSidebar(patch: SidebarPatch): Promise<void>; // see Sidebar
  expand(paths: string[]): void;             // uncollapses the collapsed ones among `paths`
}
```

- **Opening.** `open` creates the `ConversationStore`, fetches `GET /snapshot`, hydrates, then reconnects the stream: a new EventSource whose `open` lists every hydrated store at its `seq` (the snapshot's, then each applied event's). The registry holds one EventSource at a time: a reconnect closes the current one, detaching its handlers, before opening the next, so frames never interleave across sources. Switching between opened conversations costs nothing.
- **Eviction.** The store on screen (`show`, while `ConversationRoot` is mounted) is never evicted. Released stores, the others, stay opened and keep streaming until a hydrate reconnects the stream anyway; then all but the 3 most recently opened or left are evicted, leaving the cursor list without an extra reconnect. Eviction isn't `drop`: the store isn't marked closed, and opening the agent again creates a new store from a snapshot.
- **Refetch.** `resync`, and an `agent_status` that turns an opened agent `ready`, run opening again for that store. Until it is hydrated again it ignores its frames and is left out of reconnect URLs, so a reconnect meanwhile doesn't resync it twice; what it missed replays after the reconnect that follows the hydrate.
- **Frames.** `event` frames are buffered per store and applied with one `applyBatch` per animation frame, or after 100 ms or on `visibilitychange` (a hidden tab gets no animation frames). Every other frame, a stream error or close, and a reconnect apply the buffers first, so effects keep the stream's order and reconnect cursors count every received event. Each event's side effects (`git_status` invalidation, the `ready` refetch) run as the batch reaches it; a refetch discards the rest of the store's buffer. `agent` / `agent_closed` / `catalog` / `branch` / `sidebar` / `baseline` → `live`. `agent_closed` also drops the store; if it was on screen, the route shows it as closed (see Sidebar). On `baseline`, a hydrated store whose agent is missing from `baseline.agents` (closed while disconnected, or not restored by a server restart) is handled as `agent_closed`, and so is a snapshot fetch answering `agent_not_found`; a store still fetching its snapshot is left to that snapshot. A server restart restores its agents under the same ids ([`01-server.md`](01-server.md), AgentManager, "Restarts") with new event logs, whose seqs start again from 1, so a hydrated store's cursor may name an event of the new log. Their `startedAt` changes too, so a hydrated store whose agent has another `startedAt` in the baseline than in the store refetches its snapshot instead of replaying (as does one whose exited agent was restarted while the stream was down); a cursor ahead of the new log resyncs anyway. Each baseline also prunes the composer drafts of agents it doesn't list, except those of stores still fetching their snapshot. The first baseline after losing a stream that had one (an error, or a stale stream reopened) asks the service worker to check for a new version (`checkForUpdate`, `features/pwa/register-sw.ts`), since the server may have restarted to serve a new build; reconnects after hydrates don't. Every `catalog` frame invalidates the `sessions` and `projects` queries, keeping `/sessions` and the project picker fresh and in order; the server sends one only when the streamed list changes (see Session watcher).
- **Attention.** Background stores re-snapshot too, so snapshots must not clear attention. The registry acks (`POST /ack`) only the conversation on screen (the one passed to `show`): when the route mounts, on `visibilitychange` to visible, on window `focus` (switching desktop windows fires no `visibilitychange`), and when an `agent` frame raises its attention while the page is visible and `document.hasFocus()`.
- **Liveness.** EventSource reconnects on its own with `Last-Event-ID`. When it gives up (`CLOSED`), or a snapshot fetch fails, the registry retries with backoff (1, 2, 5, 10 s). On visible, window `focus` or `online`, a closed stream or one silent (no frame, no ping) for 35 s is reopened. Each store's `connection` mirrors the stream's state, or `connecting` while its own snapshot is in flight (`reconnecting` / `offline` while it is retried).

### Shell and routes

`AppShell` switches on `(min-width: 1024px)`: laptops, every iPad in landscape and the 12.9" iPad Pro in portrait get the desktop shell; phones (landscape included) and other iPads in portrait get the phone shell. The desktop shell follows the mockup [`mockups/redesign.html`](mockups/redesign.html), screen E; its chrome lives in `features/desktop` and the sidebar's in `features/sidebar`, chosen once per screen (`useIsDesktop`), around the shared components (rows, transcript, composer, review panel).

| | Desktop (≥1024px) | Phone (<1024px) |
|---|---|---|
| Layout | The sidebar on the backdrop (`--canvas` under the palette's glow, no border) at the left; the screens' panels (`DesktopPanel`: 16px corners on the page surface) in the content column, inset 8px from the window and from each other | Full-bleed screens on the backdrop ([`03-web-client.md`](03-web-client.md), "Phone shell") |
| Sidebar | 280px, shown on load, on every route; collapsed to a 52px strip by its toggle (⌘B) only; not persisted | None: the inbox at `/` lists the conversations ([`03-web-client.md`](03-web-client.md), "Phone shell") |
| `/` | A panel with "Pick a conversation or start a new one" and New conversation (the project picker), centred | The inbox: filter tiles, then the overview's conversations under Needs you, Active and their groups ([`03-web-client.md`](03-web-client.md), "Inbox") |
| Back button | None on the conversation header, `/sessions`, "Conversation closed" and other placeholder screens | The phone header's (`PhoneBackButton`) on every screen but `/`: the previous in-app entry, else its fallback (`/`, or the conversation from its review and tree pages) in place of this entry |
| Back chevron on settings | Shown: back to the previous page (`useCanGoBack`), `/` when settings is the first page | The phone header's back button |
| Settings | The sidebar's footer, the strip's bottom | The inbox header's right button; the conversation's session sheet |

There are no conversation tabs: the sidebar is the only conversation list. Share, settings, `/sessions` and `/folder` render in a panel (`ScreenShell` with its 60px `PanelHeader`, or their own). The review panel (Changes, Files, Tree, and a tab per open PR) is a second panel beside the conversation's instead of a route: `/agents/$agentId/diff` and `/agents/$agentId/tree` open it and replace themselves with `/agents/$agentId` ([`07-code-review.md`](07-code-review.md), "Desktop pane").

### Sidebar

```
┌                           (⌕) (✎) ┐  Search: opens the command palette · New conversation
│ [≡ 11][∿ 2][? 2][✓ 3]             │  filters: All · Working · Needs you · Done, with counts
│      Needs you                     │  rows needing input or failed, also in their groups
│ ●    Migrate auth to OAuth…        │
│      Waiting for you · relay   4m  │  two-line row: status · title / meta … time
│      Active                        │  live agents' other rows, also in their groups, recent first
│ ●    Refresh mobile composer       │  the current row: accent-tinted
│      mobile-ui · pi-code      now  │  meta: checkout or branch · group
│ ▣    pi-code ⎇ main    [⚲][⑂][+]   │  repo label (collapses) · Pin · New worktree · + (main only)
│ ○    Sketch the review pane        │  the group's rows, live ones included
│      main                      2d  │
│ ▢    dotfiles              [+]     │  plain folder label · New conversation here
│ ✓    Speed up zsh prompt      ×    │  × on hover takes the time's place
│ ░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░ │  the list fades out above the footer
│ ●    Connected      [⌨][⊟][⚙]     │  footer: connection · shortcuts · toggle · Settings
└      3 agents running              ┘
```

- **Top row** (60px, `titlebar`), right-aligned: Search, a quiet round button (`SearchIcon`, `aria-label` "Search", its `title` with the palette's key in the current context, `commandKeysLabel`: "Search (⌘P)" in the app window, "Search (⇧⌘P)" in a tab), opening the command palette, which searches conversations, folders and commands ([`10-keyboard.md`](10-keyboard.md), "Command palette"); then New conversation, a quiet round button opening the project picker.
- **Filter chips** under it: All, Working, Needs you and Done, each with its inbox tile's icon in the tile's tone and the count of the rows it holds (before the filter applies), sharing the 248px between them. `tileOf` maps the status vocabulary as on the phone (Working → Working, Needs input and Failed → Needs you, Finished → Done; Idle and Closed only under All). Selected: a `brand-soft` fill, icon and count in `brand-text`; tapping the selected chip returns to All.
- **List** (`buildSidebarList`, `features/sidebar/sidebar-list.ts`, over `overviewGroups(live)`): every row is listed in its group, and the rows needing the user or running are also listed on top as shortcuts. First "Needs you", the rows needing input or failed; then "Active", the other rows of live agents (not exited), across every group; each under a heading on the rows' title column, without an icon, and its rows most recent first (`compareRecency`, the last prompt), their meta naming their group. Then the groups with all their rows (live agents, exited agents and sessions) in their order (pinned repos first, then by their first conversation, Ordering), each under a section label: the group's icon on the rows' status column, its label (13px semibold, muted) on their title column, then the branch (`liveBranch`) and a missing mark. A plain folder lists its conversations; a repo lists its legacy container conversations first, then, with linked worktrees, a row per checkout (`ListingGroupIcon`, label, branch, missing mark) over that checkout's conversations, else its main checkout's conversations right under its label (`nestsCheckouts`, read from the unfiltered group, so a filter never changes a repo's layout). While a filter applies, every checkout, repo or folder showing none of its rows drops out, an empty Needs you or Active too, and "No matches." shows when nothing is left; a row the filter keeps under Needs you or Active stays in its group as well. The filter counts count each row once. The collapsed strip's numbered list (`activeRows`) is separate: every live agent, in row order.
- **Rows:** the shared two-line `ConversationRowContent` at desktop sizes (8px padding, 14px title, 12px meta: 56px): the status in the 16px lead column (`StatusDot`), the title on the full width, the meta (`rowMeta`): "Waiting for you" or "Failed" in their status text colours, else the branch or the checkout's name, then the group's label under Needs you and Active, and the relative time at its end. The route's conversation's row has an accent tint (`--brand` 14% over `--fill`), distinct from the hover's `--chip`, on both its copies when it is also under Needs you or Active. With Compact density the rows are one line: status, title, time. A live agent's row links to it; an exited agent's row restarts it and a session's resumes it (`useOpenConversation`, `features/catalog/open-conversation.tsx`): every row is off while one opens, and sessions and exited agents in a missing folder never open; a row whose restart or resume runs shows Working. Each row's `×` (`DeleteButton`, "Delete {title} ({folder})") takes the time's place with a fine pointer on the current, hovered or keyboard-focused row, and shows on every row on coarse pointers.
- **Collapse.** Repo and plain-folder labels collapse their groups (a missing folder's label stays static): the label's title is a Radix Collapsible trigger with `aria-expanded`, its chevron shown on hover or focus while open, and the rows open and close with the app's collapsible animation (150 ms height). Collapsed, the label shows its hidden rows' `StatusMark`s (`hiddenMarks`: Working, then the most urgent of Needs input, Failed and Finished) and, while it holds the route's conversation, the current row's tint. The state is the server's (`registry.setSidebar({ collapsed })`, Sidebar state); while a filter applies, every group shows open and the labels don't toggle. Opening a conversation by any route uncollapses its groups (`ConversationRoot` calls `registry.expand([cwd, layout repo])` once).
- **Actions**, shown on hover or keyboard focus with a fine pointer: Pin (filled, and always shown, while pinned) and New worktree on repo labels; "+" (`POST /api/agents { cwd }`, a spinner while it starts) on plain-folder labels, checkout rows and a repo label without linked worktrees (for its main checkout), never in a missing folder or a container; Remove worktree on linked and missing worktree rows. Selecting a checkout row opens its latest-active conversation (`useSelectFolder`; a folder without conversations gets a new one, a missing folder opens only a live one, else `/folder`); on `/folder` the folder's checkout row is `aria-current`.
- **Footer** (60px): the connection (`ConnectionIndicator`: a neutral dot while connected, green being Finished's; a pulsing faint dot while connecting; red while offline) beside "Connected" (or the state) over "N agents running", then the shell's Keyboard shortcuts and Toggle sidebar buttons, and Settings, all round quiet buttons.
- "Loading…" shows until the first baseline; with no group at all, "No conversations yet."

**Strip** (`SidebarStrip`, 52px, while the sidebar is collapsed): Toggle sidebar at the top (below the title bar area under Window Controls Overlay); the live conversations (`activeRows`, in row order) as 40×30px pills with 12px corners, numbered (1–9 are their ⌘K slot), each number led by its `StatusDot`, a blank of its width when Idle so only states worth a glance show, the current one in the accent tint; each named "{n} {title} ({folder}), {status}", with a tooltip "{title} · {folder}". At the bottom the connection dot, New conversation and Settings.

A conversation closed while on screen by something other than its own Delete (the idle sweep, worktree removal, another tab) shows "Conversation closed" with New conversation, plus Reopen when its session is still listed with its folder on disk.

### Layout

- **Widths** (`features/desktop/desktop-layout.ts`): the sidebar 280px (`SIDEBAR_WIDTH`) or the 52px strip (`STRIP_WIDTH`), toggled only by the user; the panels sit 8px (`PANEL_GAP`) from the window's edges and from each other. Beside the open review pane the main panel is always `(100vw − 280px − 16px) / 2`, the equal split it gets beside the docked sidebar, uncapped; the pane takes the rest, `100vw − --side-width − 16px − main`. With the sidebar docked the two panels are equal; collapsing it to the strip gives the freed 228px to the pane, and the main panel keeps its width (1280px window: 492 + 492 docked, 492 + 720 beside the strip). The shell sets `--side-width`, `--panel-gap` and `--pane-width` from the module's constants (`shellStyle`); the main panel takes the room left of the pane.
- **Main panel:** the conversation header (60px), then the transcript and the composer dock in one centred column, `max-w-[46rem]` with `px-6`, fitting the panel; the dock floats over the transcript's bottom ([`03-web-client.md`](03-web-client.md), "Conversation screen").
- **Review pane:** a panel of its own, `--pane-width` wide, beside the main panel, its 60px header level with the conversation header. With it open for the conversation (persisted per conversation, with its tab), each panel has its own scroll. `/diff` toggles it on Changes, `/tree` opens it on Tree, a `#N` reference or a sent message naming PRs on a PR's tab. Below 1024px the pane isn't rendered and the review panel is the `/agents/$agentId/diff` page. Details in [`07-code-review.md`](07-code-review.md).
- **Diffs.** `DiffViewer` is unified at every width, in the pane and the transcript alike.
- **Conversation sheets.** On desktop, extension dialogs (`DialogHost`) and the trust prompt (`TrustSheet`) are non-modal sheets portalled into the main panel (their `container` prop; all but the `editor` dialog are centred in it as a card, `sheetCenteredOnDesktop`) with a `ScopedOverlay` dimming only that panel, so the sidebar and the rest of the page stay usable. Clicks outside the sheet don't answer it, and neither does Escape pressed outside it; Tab can leave the sheet (`SheetContent loopFocus={false}`), skipping the covered panel, which is `inert` while it's open. Inside a dialog, Escape, Cancel and × answer `cancelled`; the trust prompt answers only through its buttons. User-initiated action sheets (rename, model, thinking, stats) stay page-modal. On phone, dialogs and the trust prompt are modal bottom sheets, and outside taps don't cancel them.

## Stream consumers

- **Web client.** The registry is the only stream client (`streamUrl(cursors)` in `lib/api.ts`). The inbox, the badge sync and the share screen read agents from `live`; the web client doesn't poll `GET /api/agents`, which stays for the harness and scripts. After `POST /api/agents`, `useOpenAgent` navigates and the registry opens the store; the `agent` frame updates the lists.
- **Server test harness** (`testing/http-harness.ts`). `harness.stream({ open?: [agentId, seq][], lastEventId? })` returns a `StreamClient` recording every frame, with `events(agentId)` yielding `{ seq, event }` for one agent in the shape tests assert on. Single-agent tests (`rpc`, `lifecycle`, `push`, `curator`) open one cursor and read `events(id)`.
- **`scripts/smoke.ts`.** Its `Sse` helper opens `/api/stream?open=<id>:<since>` and keeps that agent's `event` frames, taking `seq` from the frame. Scenario 3 asserts the first frame after `open=<id>:<snapshot seq>` has `seq = snapshot seq + 1`, and that `Last-Event-ID: <id>:<seq + 10000>` and `<id>:abc` produce a `resync` frame for the agent.
- **Tests.** `http/events.test.ts` covers the stream: baseline contents, query parsing, `Last-Event-ID` precedence per agent, per-agent `resync` alongside a replaying agent, `agent` frames per info field, `agent_closed`, backlog cutoff, pings. Unit tests: watcher throttle and list diffing, `lastPromptAt` parsing and prompt ordering, sidebar state (idempotent patches, ordering of concurrent patches, pruning) and `PATCH /api/sidebar`, HEAD reading (branch, detached, worktree `.git` file), idle sweep with a fake clock, `q` matching. Web: registry tests with a fake EventSource (refetch on `resync`, baseline-missing stores, a store whose agent's log began anew with a server restart, draft pruning, the version check on a regained stream, attention acks, stale-stream reopen, sidebar frames, optimistic sidebar changes and `expand`); sidebar grouping, labeling, ordering, pins and collapse, its list (Needs you, Active, filters), the Search button and the strip; the desktop widths and the automatic collapse.

## Limitations

- The branch shows only for folders with a live conversation; pi records no branch (F8), so folders with only on-disk sessions show none.
- The command palette searches conversation titles and folder labels only; paths and transcripts aren't searched.
- Opening or refetching a conversation reconnects the whole stream; the baseline is resent and every opened conversation replays from its cursor.
- `catalog` frames resend every session on each change.
- A prompt reorders the lists once pi has written it to the session file and the watcher has rescanned it, not when it is sent.
- A pinned path that stops being a layout repo while its folder stays (its `main` renamed, say) still shows as an empty repo group until unpinned.
- The opened set lives in the tab: after a reload only the conversation in the URL is opened; others are snapshotted when selected.
- Opened conversation stores stay in memory, and in the stream, for the tab's lifetime unless their agent is closed; navigating away doesn't release them, a reload does.
- The idle sweep closes a conversation with no new session entry for 7 days or more (counted from its start at the latest, which for an agent restored by a server restart is that restart), even with a pending dialog; answering a dialog or trusting a folder writes no entry by itself. Committed entries stay in the session file.
- Without `<agentDir>/sessions` at startup there is no watcher until a restart; pi-code doesn't create pi's agent dir.
- The Mac uses the tailnet URL like other laptops. `localhost:4180` works too (one stream per tab, F11) but is HTTP/1.1.
