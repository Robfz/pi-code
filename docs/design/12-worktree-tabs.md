# Worktree tabs

A folder (plain folder, main checkout, linked worktree) holds a set of conversations. A checkout's show as tabs across the conversation header, and the sidebar lists the checkouts, not their conversations; a plain folder has no tabs, and the sidebar lists its conversations under it. Both sit below an Active list of the live ones. The header holds only the tabs and a side-pane toggle; there is no activity rail. Decisions and rationale: [`../../2026-12-11-worktree-tabs.md`](../../2026-12-11-worktree-tabs.md). Builds on [`05-desktop.md`](05-desktop.md) (shell, sidebar, conversation tabs), [`06-worktrees.md`](06-worktrees.md) (repo layouts) and [`07-code-review.md`](07-code-review.md) (review pane); where this document overlaps `01`–`11`, it takes precedence.

This document covers the server's refusal of new conversations in a container folder, then the web client: the header and its tab strip, the folder screen, the sidebar (expanded, collapsed, in the phone's sheet), Delete, the keyboard commands and the project picker; then what leaves the UI and where its functions remain.

Terms (layout terms as in [`06-worktrees.md`](06-worktrees.md)):

- **Folder**: a row of the sidebar tree: a plain folder (a `ListingGroup` of kind `folder`), a main checkout or a linked worktree (a `WorktreeGroup`), or a container (a `RepoGroup`'s own `items`).
- **A folder's conversations**: its rows in `overviewGroups(live)` (`features/sidebar/sidebar-model.ts`): every agent in `live.agents` whose cwd is the folder, exited included, plus every session no agent holds (`SidebarRow`).
- **Current folder**: on `/agents/$agentId` (and its `/tree`, `/diff` children), the cwd of the route's agent; on `/folder?cwd=`, that cwd; on other routes, none.
- **Latest-active conversation** of a folder: the first of its conversations in row order (`compareRecency`, [`05-desktop.md`](05-desktop.md), "Ordering"; the first item of its group in `overviewGroups`): the one with the latest last prompt (`lastPromptAt`); when none has a prompt, the newest by creation (`createdAt`; an agent whose session file isn't listed yet counts as created at its `startedAt`). An agent counts with its current session.

## Server: container folders

`POST /api/agents { cwd }` refuses a cwd that classifies as a container (`layoutOf(cwd)?.role === "container"`, `catalog/layout.ts`). The check sits in `AgentManager.open` (`agents/agent-manager.ts`), after `resolveCwd` (so it classifies the realpath inside `$HOME`):

```
400 { error: { code: "container_folder",
               message: "<cwd> is a repo's container folder; start conversations in its main checkout, <main>",
               main: "<main>" } }
```

- `container_folder` joins `API_ERROR_STATUS` (`packages/protocol/src/errors.ts`) at 400, beside `not_in_layout`. `main` is `layoutOf(cwd).main`, the folder `mainOf(cwd)` names. `ApiError` (`errors.ts`) takes an optional `details` object written into the envelope's `error` beside `code` and `message`; the web client's `toError` (`lib/api.ts`) keeps it on `ApiRequestError.details`.
- Existing container sessions stay resumable: `POST /api/agents { sessionFile }` (`openSession`, which calls `create` without the check), `POST /api/agents/:id/restart` and the `switch_session` command open them.
- `POST /api/worktrees` calls `open` with a linked worktree's cwd, never a container, so the check never fires for it.
- `/new`, `/clone` and `/fork` in a legacy container conversation (`new_session`, `clone`, `fork` over `POST /api/agents/:id/rpc`) still create sessions in the container, an accepted limitation: only `POST /api/agents { cwd }` enforces the ban.

## Header

`ConversationHeader` (`features/conversation/header.tsx`), one 40px title-bar row (`titlebar`, `bg-chrome-main`), `inert` while a scoped sheet covers the column:

```
desktop
┌──────────────────────────────────────────────────────────────────────────────────────────┐
│ [◌ Fix flaky test  ×][● Desktop design…][  Refactor catalog][+]                     [◨•] │
└──────────────────────────────────────────────────────────────────────────────────────────┘
  tab strip (scrolls sideways; the current tab marked and scrolled into view)   side-pane toggle

phone (<1024px)
┌──────────────────────────────────────────────────────┐
│ [‹][☰] [◌ Fix flaky…  ×][● Desktop…][  Refa… │[+][◨•]│
└──────────────────────────────────────────────────────┘
  Home · sheet · tab strip (scrolls; × on the current tab only) · "+" and the pane link, outside the scroll
```

- **Desktop**: the tab strip, then the side-pane toggle at the row's right end.
- **Phone**: `HomeBackButton` (‹, `/`), the `SidebarSheet` button ("Conversations"), the tab strip, then "+" and the side-pane link, both pinned outside the strip's scroll.
- The conversation's title stays the page's `<h1>`, visually hidden (`sr-only`), from `conversationTitle`.
- The status bar keeps its "Working" with a spinner below 640px (`StatusBar`); above, the current tab's spinner marks a working run.

### Tab strip

`ConversationTabs` (`features/conversation/conversation-tabs.tsx`): a `nav` named "Conversation tabs" holding the current folder's conversations.

- **Plain folders** have no strip (their conversations are the sidebar's rows, below): `TabsHeader` puts a `flex-1` spacer in its place, so the side-pane toggle stays at the row's right end, and offers no "+" (the sidebar's header has it).

- **Source**: `folderTabs(groups, cwd)` (`sidebar-model.ts`) over `overviewGroups(live)`: the rows of the folder group, worktree sub-group, or repo group's own `items` (a container) whose cwd is `cwd`. The route's agent is always among them (it is in `live.agents`).
- **Order**: by conversation creation, oldest first, ties by row key: `SidebarRow.createdAt` (epoch ms) is the session's `createdAt`, else, for an agent whose session file isn't listed yet, its `startedAt`. Agent `startedAt` alone would reset on every restart and move the tab; prompting moves nothing.
- **Tabs**, 32px tall, 112–208px wide on desktop and 80–144px on phone, each its `StatusMark`, truncated title (the row's, `title` attribute the full one) and ×:

| Conversation | Mark | Selecting the tab |
|---|---|---|
| Live agent (`isLive`) | `StatusMark` of `agentStatus(agent)`: spinner for Working, dot for Needs input, Failed, Finished, Idle | Link to `/agents/$agentId` |
| Exited agent | none (Closed) | `POST /api/agents/:id/restart`, then navigates to it |
| Session no agent holds | none; the Working spinner while its resume runs | `useOpenAgent().mutate({ sessionFile })`, then navigates |
| Session or exited agent in a missing folder (`SidebarRow.missing`, `layout.missing`) | none | Disabled; its × still deletes |
| Legacy container conversation (the strip of a container) | by its kind, as above | By its kind, as above: resuming is allowed |

  A live agent in a missing folder stays openable ([`06-worktrees.md`](06-worktrees.md), "Grouping model"). Selecting goes through `useOpenConversation(row)` (`conversation-tabs.tsx`: navigate, restart or resume by the row's kind), shared with the sidebar's rows and ⌘K N/P; every tab is disabled while a restart or resume runs, and failures toast.
- **Current tab**: the route's agent, `aria-current="page"`, on `sidebar-accent` with the foreground colour, scrolled into view when it changes (`scrollIntoView({ block: "nearest", inline: "nearest" })`). On `/folder` no tab is current.
- **×**: "Delete {title}" (`aria-label`), opens the Delete dialog (Delete, below). Desktop: on every tab; with a fine pointer it shows on the current tab and on a hovered or keyboard-focused one, as the sidebar rows' `×` does ([`09-ui-overhaul.md`](09-ui-overhaul.md), "Layout"); on coarse pointers always. Phone: only on the current tab. Disabled with a spinner while its delete runs.
- **"+"**: "New conversation in {folder label}", `POST /api/agents { cwd }` (`useOpenAgent`), spinner while pending. On desktop it follows the last tab inside the scroll; on phone it sits outside the scroll, after it. No "+" on the strip of a container (the server refuses it) or of a missing folder.
- **Overflow**: tabs scroll sideways with no visible scrollbar (`no-scrollbar`); focus rings are inset so the scroll box doesn't clip them. Volume is the user's to trim by deleting.
- Under Window Controls Overlay the strip sits in the header's `titlebar` row; its links and buttons are `no-drag`.

### Side-pane toggle

The review pane ([`07-code-review.md`](07-code-review.md), "Desktop pane") opens from one header button, `PaneToggle` (`header.tsx`):

- **Desktop**: a ghost icon button "Toggle side pane", `aria-expanded` following `paneOpen`, `aria-controls` the pane (`ReviewPane`'s `<aside id="review-pane">`), `PanelRightOpenIcon` while closed and `PanelRightCloseIcon` while open. It calls `togglePane(agentId)`: the pane opens on `tabOf(review, paneTabs(prs, opening))` (the stored tab, else Changes). The pane's own tabs (Changes, Files, Tree, then one per open or opening PR) switch it. The pane's Close moves focus to this button.
- **Phone**: a link "Side pane" to `/agents/$agentId/diff`, the review page ([`07-code-review.md`](07-code-review.md), "Phone page").
- While `gitStatus.dirty`, a `status-input` dot (`data-testid="pane-dirty"`) sits on its top-right corner and its name ends in ", uncommitted changes".

The other ways in stay: `/diff` toggles the pane on Changes, `/tree` opens it on Tree, a `#N` reference or a sent message naming PRs on a PR's tab, the turn footer's files chip opens Changes, and line references open Files.

### Title bar spacing

There is no `--rail-width` (`index.css`). With the pane open, the conversation column is half of what the open sidebar (`--sidebar-width`, 280px) leaves, `--conversation-width: calc((100vw - var(--sidebar-width)) / 2)`, whether the sidebar is open or collapsed to its strip; the pane takes the rest, so collapsing the sidebar widens only the pane. Under Window Controls Overlay:

- the conversation screen's root sets no `--titlebar-right`: with the pane closed the conversation header reaches the window's right edge and its `titlebar` padding clears the browser's controls itself;
- with the pane open, the conversation column sets `--titlebar-right: calc(100vw - var(--titlebar-left, 0px) - var(--conversation-width))`, the pane's width, and the pane header, at the right edge, pads clear of the controls with the default `0`.

## Folder screen

`/folder?cwd=<absolute path>` (`FolderScreen`, `features/folder/folder-screen.tsx`; `validateSearch` keeps a string `cwd`, and a missing one redirects to `/`) is a folder with no tab selected, for when there is no conversation to show: a missing folder without a live latest-active conversation, a container's remaining legacy tabs, and a folder whose conversation on screen was just deleted (Delete, below). A folder on disk with no conversations doesn't land here when selected: pi starts there (Sidebar, "Selecting a row").

```
┌ [‹][☰] [  Refactor catalog][  Notes on…][+] ┐   header: strip, no current tab (phone: ‹ and ☰ first)
│                                              │
│       No conversation open in pi-code/wt     │   one muted line
│                                              │
└──────────────────────────────────────────────┘
```

- **Header**: as the conversation's, with the folder's strip ("+" where the strip allows it) and no current tab, none for a plain folder; no side-pane toggle (the pane belongs to a conversation).
- **Body**, one muted line in the transcript column (`max-w-[46rem]`):
  - a folder on disk: "No conversation open in {label}"; the strip's "+" (a plain folder: its sidebar header's) starts one, and nothing starts pi on its own;
  - a missing folder: "This folder is gone from disk."; its tabs stay deletable;
  - a container: "Conversations start in a checkout: main or a linked worktree."

## Sidebar

`Sidebar` (`features/sidebar/sidebar.tsx`), docked at 280px or inside `SidebarSheet`: a titlebar row, the Active list and the folder tree in one scroll area, and a footer.

### Expanded

```
┌ [⊟]                                   [⌨] ┐  titlebar: toggle sidebar · keyboard shortcuts
│ Active                                    │  live agents, any folder (hidden when none)
│   ◌ Fix flaky test       pi-code/wt  now  │  mark · title · folder label · last prompt
│   ● Desktop design doc   pi-code/main 2m  │
│                                           │
│ 📂 Open folder                            │  project picker
│ ▾ pi-code ●                    [⚲][⑂+]    │  repo with linked worktrees: collapsible header
│ │ main  ⎇ main  ●                         │  main checkout row: branch (live only) · marks
│ │ worktree-support  ⎇ wt  ◌          [×] │  linked worktree row: marks · Remove worktree (on hover)
│ │ old-spike  missing                 [×] │  missing worktree row
│ ▾ atlas ●                      [⚲][⑂+]    │  no linked worktrees, legacy container conversations: selectable header
│ │ main                                    │  its main checkout row, nested
│ phoenix  ⎇ main  ●             [⚲][⑂+]    │  repo with neither: one row → main checkout
│ ▾ Kepi/notes  ⎇ main               [+]    │  plain folder: collapsible header · New conversation
│ │ ◌ Draft the README             now [×] │  its conversations: mark · title · last prompt · Delete (on hover)
│ ● Live                               [⚙]  │  footer: connection · Settings
└───────────────────────────────────────────┘
```

- **Active**: every live agent (`activeRows(overviewGroups(live))`), in row order, as [`05-desktop.md`](05-desktop.md) describes it (mark, title, PR number, folder label, time; hidden while none is live), without a `×`. A row is a link to `/agents/$agentId`: its folder becomes the current folder (its row highlighted) and its tab the current tab (under a plain folder, its row); `ConversationRoot`'s `registry.expand([cwd, layout repo])` uncollapses a collapsed repo or plain folder holding it.
- **Tree**: every group of `overviewGroups(live)`, pinned repos first, then by their first conversation ([`05-desktop.md`](05-desktop.md), "Ordering"), as rows with no conversation rows under them, except a plain folder's:
  - a **folder group** (a plain folder) is a collapsible header over its conversations' rows (Plain folders, below), indented under the folder icon (`worktreeSubgroupGuideClass`);
  - a **repo group with linked worktrees** (any `WorktreeGroup` of role `worktree`, missing ones included) **or with legacy container conversations** (`group.items`) is a collapsible header (Radix Collapsible, the app's 150 ms animation) over its main checkout's row, then its linked worktrees' rows, indented under the repo icon (`worktreeSubgroupGuideClass`);
  - a **repo group with neither** is one row, the repo's label, which opens its main checkout.
- **Row** (and header): 28px, `ListingGroupIcon` (folder, repo, worktree), label (the group's label; `main` for a `.worktrees` layout's main checkout), branch (`liveBranch`, while the folder has a live agent), `MissingMark` for a missing folder, then the aggregate marks, then its actions. The path is the label's `title`.
- **Aggregate marks**: `hiddenMarks(rows)` over the row's conversations: Working while one streams or starts, then the most urgent of Needs input, Failed and Finished, each read through `agentStatus`. A main checkout or worktree row counts its own conversations; a collapsed plain folder header its own, an expanded one none (its rows carry their marks); a repo's single row `allRows(group)`; a collapsed repo header `allRows(group)`; an expanded repo header only its container's `items` (legacy, below). While a row's restart or resume runs, it shows the Working spinner.
- **Collapse**: repo headers and plain folder headers (not a missing folder's, which the server would prune at once), through `registry.setSidebar({ collapsed })`, stored by the repo folder's or the folder's path. The header's title toggles it, and its chevron turns as in [`05-desktop.md`](05-desktop.md). `sidebar.collapsed` entries for checkout cwds, still accepted and pruned by the server, change nothing.
- **Actions**: Pin and New worktree (`NewWorktreeButton`) on every repo row, with or without linked worktrees; Remove worktree (`RemoveWorktreeButton`, compact: an `XIcon`) on linked and missing worktree rows, shown on fine pointers only while the row is hovered or holds keyboard focus; "+" on a plain folder's header ("New conversation in {label}", `POST /api/agents { cwd }` through `useOpenAgent`, then navigate; a spinner while pending), except a missing folder's. Main checkout rows have none.
- **Plain folders**: the header's rows are the folder's conversations in row order (the latest-active first), each 28px: `StatusMark` of `agentStatus` (the Working spinner while its restart or resume runs), title, last prompt (`formatRelative`, refreshed every minute), and a `×` (`DeleteButton`, "Delete {title} ({folder})"). With a fine pointer the `×` takes the time's slot on the current, hovered or keyboard-focused row; on coarse pointers it always shows after the time. A row opens its conversation through `useOpenConversation`: a live agent's row is a link to `/agents/$agentId`, an exited agent's restarts and a session's resumes. A session or exited agent in a missing folder doesn't open (`rowOpenable`); every row is off while a restart, resume or new conversation runs. No PR number, no folder label.
- **Selecting a checkout or repo row** (`useSelectFolder`, `features/sidebar/select-folder.ts`) opens the folder's latest-active conversation through `useOpenConversation`, by its kind: a live agent → navigate to `/agents/$agentId`; an exited agent → `POST /api/agents/:id/restart`, then navigate; a session → `POST /api/agents { sessionFile }` (`useOpenAgent`), then navigate (pi spawns, possibly into the trust prompt; F10). A folder on disk with no conversations → `POST /api/agents { cwd }` (`useOpenAgent`, the strip's "+" path), then navigate to the new agent, whose composer starts the conversation; a container is never selected without conversations, so this never meets `container_folder`. A missing folder opens its latest-active conversation only when that is a live agent, else `/folder?cwd=`. Selecting the current folder's row changes nothing. Rows are disabled while a restart or resume runs (`busy`); failures toast. In the sheet, `onSelect` closes it.
- **Highlight**: the current folder's row (or, for a container, its repo header) is `aria-current="page"` on `sidebar-accent` with the foreground colour; a collapsed repo whose folders hold the current one highlights its header. Under a plain folder the route's agent's row is the highlighted one; collapsed, the folder's header is, while it is the current folder.
- **Legacy container conversations**: a repo header in the container layout is selectable only while its container has conversations (`group.items`, sessions made before the ban); selecting it opens the latest of them, and the header's strip shows them as tabs, without "+". While selectable, the header's title selects and the chevron alone toggles the collapse. A repo without linked worktrees is such a header, its `main` row nested, while it has any. Once they are all deleted, the header is a plain collapsible header again, or, without linked worktrees, the single row that opens `main`.
- **Missing folders**: their rows show `MissingMark`. A missing checkout's stays selectable: the strip shows its tabs, disabled but deletable, and Remove worktree stays on a missing worktree's row. A missing plain folder's header neither collapses nor offers "+"; its rows open only live agents and all delete.
- **Open folder**: between the Active list and the tree, once the first baseline has loaded: a full-width ghost button, `FolderPlusIcon` and "Open folder", opening `ProjectPicker` titled "Open folder".
- **Footer** (40px, `px-4`, under the scroll area): `ConnectionIndicator` (`features/sidebar/connection-indicator.tsx`), then, at the right end, Settings (icon link to `/settings`, "Settings"). The indicator reads the tab's one stream (`useLive((s) => s.connection)`, `live-registry.ts`; F8): role `status`, `data-testid="connection"`, `data-state` the connection; a `status-online` dot with the label visually hidden while live, a pulsing `status-idle` dot with "Connecting" or "Reconnecting", a `status-error` dot with "Offline".
- "Loading…" shows until the first baseline; with no group at all, "No conversations yet."

### Collapsed strip

`SidebarStrip` (`features/sidebar/sidebar-strip.tsx`), the 40px `aside` `AppShell` renders while the docked sidebar is collapsed:

```
┌────┐
│ ⊞  │  Toggle sidebar
│ 1  │  Active, numbered: position = ⌘K 1–9 slot
│ 2  │  number tinted by status (input, failed, finished, idle)
│(3) │  Working: the number inside the spinner
│ ●  │  10th and later: its StatusMark, no number
│    │
│ ●  │  connection
│ 📂 │  Open folder
│ ⚙  │  Settings
└────┘
```

- **Top**: the "Toggle sidebar" button (focus handling in [`10-keyboard.md`](10-keyboard.md), "Toggle sidebar").
- **Active**: a `nav` named "Active conversations" listing `activeRows(overviewGroups(live))` as 32px square links to `/agents/$agentId`, in the Active list's order, scrolling vertically when they overflow. The first nine show their position in tabular figures, tinted by `agentStatus`: `text-status-input` (Needs input), `text-status-error` (Failed), `text-status-done` (Finished), `text-status-idle` (Idle); Working shows the number in `muted-foreground` inside a spinning `LoaderCircleIcon` ring, `StatusMark`'s spinner. Later entries show their `StatusMark` alone. Each is named "{n} {title} ({folder label}), {status word}", with a tooltip on the right, "{title} · {folder label}"; the route's agent's is `aria-current="page"` on `sidebar-accent`.
- **Bottom**: the connection indicator (its dot, the label as `title` and visually hidden), Open folder (icon button, "Open folder", the same picker) and Settings.
- `ShortcutsButton` sits only beside the toggle in the expanded sidebar's titlebar row; the help screen stays on ⌘K H.

### Phone

`SidebarSheet` holds `Sidebar` with its close button in the titlebar row: the Active list, Open folder, the tree and the footer (connection, Settings), the same as docked; selecting a row, an Active row, a plain folder's "+", a picked folder or Settings closes it. `HomeBackButton` stays at the header's far left, the phone's way back to Home (`/`), which the sidebar doesn't link.

## Delete

`DeleteConversationProvider` (`features/sessions/delete-conversation.tsx`, mounted once in `AppShell` inside `WorktreeActionsProvider`) owns one confirmation dialog; every `×` reaches it through `useDeleteConversation()` (`confirm(target, title)`, `pending(target)`), and `DeleteButton` is the `×` of Home's and `/sessions`' rows.

- **Where**: each tab, the sidebar's plain-folder conversation rows, Home's "Open conversations" and "Recent sessions" rows, and `/sessions` rows (a session held by an agent deletes that agent's conversation). Active rows have none.
- **Dialog**: "Delete {title}?", "It moves to the Trash, and pi stops if it's running.", Cancel (outline) and Delete (destructive); dismissible. Asked for every conversation, live, exited or session.
- **Request**: `deleteSession(file)` (`DELETE /api/sessions`, which closes the agents holding the file, [`08-delete-sessions.md`](08-delete-sessions.md)); an agent without a session file yet (F8) is closed (`DELETE /api/agents/:id`), there being nothing on disk, so deleting the tab of a just-started agent stops its pi. Then `registry.drop` and the `sessions` and `projects` queries are invalidated. Failures toast with the server's message; success shows nothing.
- **The conversation on screen**: deleting it navigates to `/folder?cwd=<its cwd>`, the rest of its tabs shown and none selected, so no other conversation restarts or resumes; with none left, pi starts there only from the strip's "+"; a plain folder left without conversations drops out of the sidebar, so only Open folder (or ⌘K C) starts one there. A container folder left without conversations navigates to `/`.
- `×` labels: "Delete {title}" on tabs, "Delete {title} ({folder})" on the sidebar's, Home's and `/sessions` rows. A `×` is disabled with a spinner while its own request runs.

## What leaves

Deleted from the UI, with their code:

- **The activity rail**: `ReviewRail` (`features/review/review-rail.tsx`), its `--rail-width`, `data-rail-tab` and `rail-dirty`.
- **From the header**: the breadcrumb (`Breadcrumb`, `folderSegments`, `breadcrumb-folder`, `header-branch`), the `⋮` menu ("More": Tree, Diff, Fork…, Clone, Compact…, Rename…, New session, Stop, Delete), the Fork… and Compact… buttons (`HeaderAction`, the separator), `DensityMenu`, the header's `ConnectionIndicator` (`features/conversation/connection-indicator.tsx`, and `selectConnection`) and `RunState` (`header-run-state`).
- **Stop**, everywhere: the "Stop or delete {title}?" dialog, `StopOrDelete.stop` and `.dismiss`, the "Stop or delete …" `×` labels on the sidebar's, Home's and `/sessions`' rows, the `⋮` item, and the exited-agent panel's Stop (`AgentStatePanel` keeps Restart). The composer's Stop (`abort`) and Stop & edit are a different action and stay.
- **From the sidebar**: the search input with its clear button, debounce (`SEARCH_DEBOUNCE_MS`) and "Searching…" / "No matches." states; the "New conversation" button; the per-row "+" (`newHere`) on repos and checkouts; the conversation rows under repos and checkouts (`rowList`); worktree collapse.
- **The old tabs**: `tabRows`, `SidebarOpenContext`, `useConversationTabsShown` (`features/sidebar/sidebar-open.ts`).

Kept for a future command palette: `searchSessions` (`lib/api.ts`), `queryKeys.sessionSearch`, `GET /api/sessions?q=`, `buildSidebarGroups`'s `query` and `known` options and `agentMatches`.

Where the functions remain:

| Function | Path |
|---|---|
| Fork | `/fork` |
| Compact | `/compact [instructions]` |
| Clone | `/clone` |
| Rename | `/name <name>`; `/name` alone opens the rename sheet |
| New session in the same agent | `/new` |
| New conversation in the folder | the strip's "+"; a plain folder's "+" in the sidebar; selecting a folder without conversations; Open folder; ⌘K C |
| Delete | the tab's `×`; a plain folder's sidebar rows; Home and `/sessions` rows |
| Transcript density | Settings, "Transcript density" |
| Tree | `/tree` (desktop: the pane's Tree tab, also through the toggle; phone: the tree page) |
| Changes, Files, PR tabs | the side-pane toggle (desktop) or link (phone), `/diff`, `#N` references, the files chip, line references |
| Connection state | the sidebar footer, the collapsed strip |

## Keyboard

[`10-keyboard.md`](10-keyboard.md)'s keymap and command ids stay; `ShellCommands` (`features/keyboard/shell-commands.tsx`) computes the lists when a command runs:

- **⌘K N / ⌘K P** step through the current folder's tabs, `folderTabs(overviewGroups(live), currentFolder)` without the disabled ones (a plain folder's conversations in the same creation order, though it shows no strip), wrapping at both ends. With no current tab (`/folder`), N opens the first and P the last. Opening a tab is selecting it: a past session resumes and an exited agent restarts (`useOpenConversation`), spawning pi. Without a current folder (Home, Settings, `/sessions`, a closed conversation) or tabs, they do nothing.
- **⌘K 1–9** (and ⌘1–9 in the Chrome app window) open the Active list's position, `activeRows(overviewGroups(live))[n − 1]`, whether the sidebar is open, collapsed or a sheet: the numbers of the collapsed strip. Active rows are live, so these never restart or resume. An empty position does nothing.
- ⌘K C opens the project picker titled "New conversation", ⌘K B and ⌘B toggle the sidebar, ⌘K H the help screen.

## Project picker

`ProjectPicker` (`features/catalog/project-picker.tsx`) keeps its rows and path field, each starting a conversation (`POST /api/agents { cwd }`); it opens from Open folder (footer, collapsed strip) titled "Open folder", from ⌘K C titled "New conversation", and from Home. A container picked by any of them (a recent project with `layout.role === "container"`, the path field, a suggestion) gets the server's `container_folder`: the picker shows `toast.warning("{container} is a repo's container folder; opening its main checkout, {main}")` and runs `POST /api/agents { cwd: details.main }`, then closes and navigates as usual. A `container_folder` without `main` shows the error inline, as other open errors.

## Lost and accepted

- **Elapsed run time**: the header shows no "Working · 2m 13s"; the tab's spinner marks the run. The live-status row's timer and tool rows' durations stay where they show ([`09-ui-overhaul.md`](09-ui-overhaul.md)).
- **Stop**: pi runs until the conversation is deleted, its worktree goes through Remove worktree, the server shuts down or the idle sweep closes it after 7 days without activity (`IDLE_AFTER_MS`, `agents/idle-sweep.ts`; F9). An exited agent stays in the registry until restarted, deleted or swept.

## Affected documents

This document overrides, without editing them:

- **`02-api-contract.md`**: "Conventions" (the 400 codes gain `container_folder`), `POST /api/agents` (the refusal and its `main`).
- **`03-web-client.md`**: "Routes" (`/folder`), "Shell and sidebar" (the table's Sidebar, Settings and Review panel rows; the Active, Rows, Row, Collapse, Actions and Search bullets), "Stop and Delete", "Conversation screen" (the sketch, the Header bullet, the activity rail paragraph), "Status bar" (the header's timed run state), "PWA" → "Window Controls Overlay" (the rail's width in `--titlebar-right`).
- **`05-desktop.md`**: "Shell and routes" (the table, "Conversation tabs"), "Sidebar" (the sketch, Active, Rows, Groups, Collapse, Actions, Search, Home's and `/sessions`' `×`), "Layout" → "Review pane" (the rail), "Stream consumers" → "Tests" (the conversation tabs), "Limitations" (sidebar search).
- **`06-worktrees.md`**: "Web client" → "Sidebar" (the sketch and its bullets), "Grouping model" (the sidebar's headers and their `+`), "Project picker" (container rows).
- **`07-code-review.md`**: "Desktop pane" (the activity rail, the sketch, Close's focus, Window Controls Overlay), "Tests" (the rail).
- **`08-delete-sessions.md`**: the introduction (Stop as a user-facing action), "The `×` rule", "Header menu", "Stop and Delete", "Limitations" (no confirmation outside the live-agent dialog).
- **`09-ui-overhaul.md`**: "Tokens" (the activity rail in the region surfaces and hairlines; `--status-online` as the header's dot; the rail's dirty dot), "Layout" (the header up to the rail, the rail paragraph, the rail's title-bar cell), "Status vocabulary" (the conversation header's run state), "Density" (the header's density dropdown).
- **`10-keyboard.md`**: "Switch conversation", "Help screen" (the entry point in the collapsed rail), "Infrastructure" (`StopOrDeleteProvider`), "Tests" (tab order with the sidebar collapsed), "Limitations" (positions shown only in the sidebar's order).

## Tests

- **Protocol**: `container_folder`'s status (`index.test.ts`).
- **Server**: `agents/agent-manager.test.ts`: `open` on a container answers `container_folder` with `main` (both container rules: `main` and `master`); `open` on a main checkout, a linked worktree and a plain folder is unaffected; `openSession` of a container session and `restart` of a container agent succeed. `agents/lifecycle.test.ts`: `POST /api/agents { cwd: <container> }` → 400 with the envelope's `main`.
- **Web**:
  - `sidebar-model.test.ts`: `folderTabs` (each folder kind, container items, creation order with the `startedAt` fallback, stable across prompts and restarts), the latest-active pick, `tabRows` gone.
  - `sidebar.test.tsx`: a plain folder's conversation rows (order, marks, time, no PR chip or label), opening them by kind (live, exited, session), "+", collapse stored on the server with hidden marks, `×` and Delete, a missing plain folder, the current row; no conversation rows under repos and checkouts; collapse on repo headers, not on checkouts; a repo without linked worktrees or legacy conversations as one row opening its main checkout; aggregate marks per row kind; selection by latest-active kind (live, exited, session, missing) and of a folder without conversations (`POST /api/agents { cwd }`, then the new agent); the highlight; legacy container headers (selectable only with conversations; a repo without linked worktrees as a header with `main` nested, back to one row once they're deleted); Pin, New worktree, Remove worktree; the footer (connection from `live`, Open folder, Settings); no search or New conversation; Active rows without `×`. A new `sidebar-strip.test.tsx`: numbers, tints, the working spinner, entries past nine, the current entry, the bottom buttons.
  - `header.test.tsx`: no strip for a plain folder; the strip's tabs per conversation kind and their order, `×` and its dialog, "+" (absent on containers and missing folders), the toggle (`aria-expanded`, `pane-dirty`), no `⋮`, Fork, Compact, density, connection or run state; phone: `×` on the current tab only, "+" and the pane link outside the scroll.
  - `conversation-screen.test.tsx`, `review-pane.test.tsx`: no rail, the pane opened by the toggle, Close focusing it, `--titlebar-right`.
  - `app-shell.test.tsx`: the collapsed strip's contents, `ShortcutsButton` only in the docked titlebar row.
  - `shell-commands.test.tsx`: N/P over the current folder's tabs (wrapping, from `/folder`, a resume on stepping onto a session, nothing without a folder), 1–9 on Active positions with the sidebar open and collapsed.
  - `catalog.test.tsx`: Home's and `/sessions`' `×` confirming Delete; the picker's container redirect (toast, `POST` of `main`).
  - `agent-state.test.tsx`: the exited panel without Stop. New `folder-screen.test.tsx`: the three bodies, the strip with "+" only on a folder on disk, no pi started on arrival; deleting the conversation on screen lands there (or on `/` for an emptied container). `test/render.tsx` mounts `DeleteConversationProvider`.
- **e2e** (`e2e/`): `harness/ui.ts` (`openReviewPane` through the header toggle; `sidebarRow` becomes folder rows and tabs helpers); `tests/conversations.spec.ts` (desktop: a plain folder's conversation rows, Open folder's picker, a row's `×` and "Delete {title}?"; mobile: the sheet's rows, no strip); `tests/review.spec.ts` (the toggle and `pane-dirty`; mobile: the side-pane link to the Diff page); `tests/multi-agent.spec.ts` (statuses on folder and Active rows); `tests/smoke.spec.ts` and `tests/stream-drop.spec.ts` (`connection` in the sidebar footer: mobile opens the sheet first). `perf/scenarios.spec.ts` keeps clicking Active links (`a[href="/agents/<id>"]`).

## Choices not in the map

1. Error code `container_folder` (400), its message, and the refusal carrying `main` in the error envelope (`ApiError` `details`, `ApiRequestError.details`), so the picker can open the main checkout of a container typed in the path field.
2. The check lives in `AgentManager.open`, covering every caller of `open`.
3. Picking a folder in the picker starts a conversation there (`POST /api/agents { cwd }`, its existing behaviour), not a selection of the folder; it is titled "Open folder" from the footer and the collapsed strip, "New conversation" from ⌘K C.
4. Container redirect toast text: "{container} is a repo's container folder; opening its main checkout, {main}".
5. A new route `/folder?cwd=` (`FolderScreen`) for a folder with no tab selected: a missing folder, a container's remaining legacy tabs, and after deleting the conversation on screen; its body is the strip and one line.
6. Its texts: "No conversation open in {label}", "This folder is gone from disk.", "Conversations start in a checkout: main or a linked worktree."
7. Tab order ties break by row key; `SidebarRow.createdAt` is new, the agent's `startedAt` the fallback before its session file is listed.
8. Phone tab width 80–144px; desktop keeps 112–208px.
9. Desktop `×` visibility follows the sidebar rows' fine-pointer rule (current, hover, focus); always shown on coarse pointers.
10. On desktop the "+" sits inside the scroll after the last tab; only phone pins it outside.
11. No "+" on a container's or a missing folder's strip.
12. Tab `×` label "Delete {title}"; Home and `/sessions` keep "Delete {title} ({folder})".
13. The same "Delete {title}?" confirmation on Home's and `/sessions`' `×`, for every conversation; its description text.
14. Deleting the conversation on screen goes to `/folder?cwd=` with no tab selected (or `/` for an emptied container), not to `/` or to another conversation, so a delete never restarts, resumes or starts pi.
15. Active rows have no `×`.
16. Side-pane toggle: "Toggle side pane", `PanelRightOpenIcon`/`PanelRightCloseIcon`, `aria-controls="review-pane"`; on phone a "Side pane" link to `/agents/$agentId/diff`.
17. The rail's dirty dot moves to the toggle (`pane-dirty`), so that signal isn't lost; the pane's Close focuses the toggle.
18. The exited-agent panel's Stop goes with Stop ("Drop Stop entirely"); Restart stays.
19. Provider and component names: `DeleteConversationProvider`, `useDeleteConversation`, `DeleteButton` (`features/sessions/delete-conversation.tsx`); `folderTabs`, `useSelectFolder`, `useOpenConversation`, `SidebarStrip`, `PaneToggle`; `ConnectionIndicator` moves to `features/sidebar/`.
20. `hiddenMarks` is reused unchanged for aggregate marks; an expanded repo header shows only its container's marks, a collapsed one all of its folders'.
21. A row shows the Working spinner while its restart or resume runs; rows are disabled meanwhile.
22. Selecting the current folder's row does nothing; a missing folder opens only a live latest-active conversation.
23. A legacy container header: its title selects, its chevron alone collapses.
24. A collapsed repo highlights its header when the current folder is inside it.
25. Collapsed strip: entries past nine show their `StatusMark` without a number; Working is the number inside the spinner ring; names and tooltips as given; Open folder uses `FolderPlusIcon`.
26. Collapsed strip order: toggle at the top, Active list, then connection, Open folder and Settings at the bottom, mirroring the footer.
27. `ShortcutsButton` stays only in the expanded sidebar's titlebar row.
28. The connection indicator reads `live.connection`; in the strip it shows the dot only.
29. ⌘K N/P skip disabled tabs; from `/folder` N opens the first tab and P the last; stepping onto a past session resumes it. Command titles stay "Previous conversation" / "Next conversation".
30. Branch chips stay on folder, main checkout and worktree rows (`liveBranch`).
31. `sidebar.collapsed` entries for checkout cwds stay on the server and are ignored by the client.
