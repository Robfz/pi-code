---
type: pi-map
---

# pi-code — Worktree tabs: decision map

Builds on `docs/design/05-desktop.md` (shell, sidebar, conversation tabs), `06-worktrees.md` (repo layouts) and `07-code-review.md` (review rail and pane).

Header: `packages/web/src/features/conversation/header.tsx` (`ConversationHeader`).
Rail: `packages/web/src/features/review/review-rail.tsx` (`ReviewRail`).
Tabs today: `features/conversation/conversation-tabs.tsx`; sidebar: `features/sidebar/sidebar.tsx`.

## Goal
- [settled] Purpose — mainly decluttering
- [settled] Header controls in use — none
- [settled] Rail — delete it; side pane's own Changes/Files/Tree tabs are what's used
- [settled] Concept shift — a worktree/folder holds a set of conversations; they show as tabs in the conversation pane instead of rows in the sidebar

## Findings
- [settled] F1 "Balanced" is transcript density (`useUiPrefs`), not thinking level; duplicated in Settings
- [settled] F2 Rail "…" is the OS window-controls overlay over a deliberately empty titlebar cell, not our code
- [settled] F3 Fork/Compact have `/fork` `/compact`; Clone/Rename/New have slash cmds; Stop/Delete only guaranteed in ⋮
- [settled] F4 Rail tabs reachable via `/diff`, `/tree`, turn footer, file refs, pane tab strip; Files only via rail or file-ref click
- [settled] F5 Green dot is the only connection indicator; `--rail-width` feeds header `--titlebar-right` spacing
- [settled] F6 Existing conversation tabs are global live agents by start time; to be replaced by per-worktree/folder tabs
- [settled] F7 Sidebar rows' only action is × (Stop/Delete); Rename/Clone/New session live only in header ⋮ + slash cmds
- [settled] F8 Connection state is one shared EventSource (`live-registry.ts`), so a single global dot in the sidebar is accurate
- [settled] F9 Without Stop, a live pi runs until Delete, worktree removal, server shutdown, or the 7-day idle sweep (`idle-sweep.ts`)
- [settled] F10 No read-only transcript view exists: opening a past session or exited agent always spawns pi (may hit the project-trust prompt)

## Sidebar
- [settled] Holds the repo/worktree/folder tree + Active conversations area — conversations leave the tree
- [settled] Search input removed from the sidebar; search lives in the command palette, which the sidebar's search button opens
- [settled] Footer holds the connection indicator, an "Open folder" button (project picker) next to Settings, and the Settings icon
- [settled] F12 Desktop has no route back to `/` from a conversation; without the sidebar "+", the project picker (new repo/folder) is reachable only via ⌘K C
- [settled] Keep a mouse entry to the project picker (open a new folder/repo) — needed per F12
- [settled] Tree lists only repos/worktrees/folders — no conversation rows
- [settled] Worktree/folder rows show an aggregate status mark of their conversations
- [settled] F13 Precedent: collapsed group headers already aggregate (`hiddenMarks`): Working if any is streaming/starting, plus the most urgent of Needs input > Failed > Finished
- [settled] Aggregate rule for worktree/folder rows — same as `hiddenMarks`
- [settled] Folders become plain rows (no collapse)
- [settled] Repos collapsible only when they have linked worktrees (aggregate marks when collapsed)
- [settled] F14 A repo can have up to three kinds of selectable folders: the container itself (container layout; can hold its own conversations), the main checkout (always listed today), and linked worktrees; in the `.worktrees` layout the repo folder *is* the main checkout
- [settled] Repo with no linked worktrees: one row that opens the main checkout's tabs
- [settled] Repo row with worktrees is a header only; conversations in the container folder are forbidden — user is migrating to the sibling `.worktrees` layout
- [settled] Existing container-folder conversations show as legacy tabs on the repo row until deleted (row selectable only while it has any)
- [settled] Ban enforced by the UI and the server (`POST /api/agents` refuses a container cwd)
- [settled] Server refuses only new container conversations; existing container sessions can still be resumed
- [settled] Open folder on a container shows a warning and opens its main checkout
- [settled] Missing worktree/folder: tabs visible, not openable, × deletes
- [settled] Repo without linked worktrees but with legacy container conversations renders as a header (legacy tabs) with its `main` row nested, until they're deleted
- [settled] `/new`, `/clone`, `/fork` inside a legacy container conversation stay allowed — user doesn't use them there; only `POST /api/agents` enforces the ban
- [settled] Selecting a folder with no conversations starts pi there (as the per-row "+" did) — no pre-agent composer
- [settled] Drop per-row "+" (tab strip "+" covers it); keep Pin, New worktree, Remove worktree
- [settled] Collapsed strip includes "Open folder"
- [settled] Selecting a worktree/folder opens its latest-active conversation; with none, shows the composer ready to start one
- [settled] Clicking an Active row jumps to its worktree/folder with that tab selected
- [settled] Selecting a worktree whose latest conversation is a past session spawns pi — user's call

## Tabs
- [settled] Tabs show every conversation of the current worktree/folder — the primary place to interact with them
- [settled] Order by conversation creation date — visual stability; use session creation time, not agent `startedAt` (resets on restart)
- [settled] Overflow — horizontal scroll accepted; volume is an incentive to delete old ones
- [settled] "+" at end of strip starts a new conversation in the current worktree/folder
- [settled] Each tab has × = Delete
- [settled] Drop Stop entirely — never used; idle sweep/shutdown bound process lifetime (F9)
- [settled] × always asks for confirmation before deleting

## Header
- [settled] Tabs replace title/branch breadcrumb
- [settled] Remove Fork, Compact (kept as `/fork` `/compact`), density (kept in Settings), connection dot (moves to sidebar)
- [settled] Add a button that toggles the side pane (Changes/Files/Tree)
- [settled] Remove ⋮ — Delete moves to tab ×, New to "+"; Rename/Clone are slash-only (`/name`, `/clone`)

## Rail / side pane
- [settled] Remove `ReviewRail`
- [settled] Side pane opened by a header button

## Mobile, collapsed sidebar, keyboard
- [settled] Mobile (<1024px) uses the same tab strip — consistency; × only on current tab, narrower tabs, "+" pinned outside the scroll
- [settled] Collapsed sidebar keeps Settings + Active conversations as a vertical numbered list (number = ⌘K 1-9 slot)
- [settled] Collapsed numbers are tinted by status (input/failed/finished/idle colours); working shows the spinner style (`StatusMark`)
- [settled] Collapsed sidebar also keeps the expand toggle and the connection indicator
- [settled] ⌘K ] / ⌘K [ cycle the current worktree/folder's tabs; ⌘K 1-9 jump to Active list positions
- [settled] Remove header `RunState` ("Working · 2m") — tab spinner suffices
- [settled] F11 `HomeBackButton` is a ‹ chevron at the far left of the header, mobile only (returns null on desktop), linking to `/` (Home: live agents + recent sessions); the sidebar has no Home link, so dropping it leaves Home unreachable from a mobile conversation
- [settled] Keep the mobile `HomeBackButton`
