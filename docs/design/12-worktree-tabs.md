# Folders and checkouts

A folder (plain folder, main checkout, linked worktree) holds a set of conversations. On desktop the sidebar lists every folder's conversations: a plain folder's under its label, a repo's under its label with a row per checkout when it has linked worktrees; there are no conversation tabs, and the conversation header holds the title, the run status, folder · branch, the Review toggle and ⋮ ([`03-web-client.md`](03-web-client.md), "Conversation screen"; [`05-desktop.md`](05-desktop.md), "Sidebar"). Decisions and rationale for the folder model: [`../../2026-12-11-worktree-tabs.md`](../../2026-12-11-worktree-tabs.md). Builds on [`05-desktop.md`](05-desktop.md) (shell, sidebar), [`06-worktrees.md`](06-worktrees.md) (repo layouts) and [`07-code-review.md`](07-code-review.md) (review pane); where this document overlaps `01`–`11`, it takes precedence.

This document covers the server's refusal of new conversations in a container folder, then the web client: selecting a folder, the folder screen, Delete, the keyboard's folder commands and the project picker.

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

## Selecting a folder

- **Checkout rows** (a repo with linked worktrees or legacy container conversations): selecting one (`useSelectFolder`, `features/sidebar/select-folder.ts`) opens the folder's latest-active conversation through `useOpenConversation` (`features/catalog/open-conversation.tsx`), by its kind: a live agent → navigate to `/agents/$agentId`; an exited agent → `POST /api/agents/:id/restart`, then navigate; a session → `POST /api/agents { sessionFile }` (`useOpenAgent`), then navigate (pi spawns, possibly into the trust prompt; F10). A folder on disk with no conversations → `POST /api/agents { cwd }`, then navigate to the new agent, whose composer starts the conversation; a container is never selected without conversations, so this never meets `container_folder`. A missing folder opens its latest-active conversation only when that is a live agent, else `/folder?cwd=`. Selecting the current folder's row changes nothing. Rows are disabled while a restart or resume runs; failures toast. A checkout row shows the Working spinner while a request it started runs.
- **"+"** on a plain folder's label, a checkout row, and the label of a repo without linked worktrees (for its main checkout): "New conversation in {label}", `POST /api/agents { cwd }` (`useOpenAgent`), a spinner while pending; none in a container or a missing folder. The desktop ⋮ menu's and the phone session sheet's "New conversation in this folder" do the same for the conversation's folder.
- **Legacy container conversations** (sessions made in a container before the ban) are listed under their repo's label before its checkouts; they open by kind like any row (resuming is allowed), and none of the container's controls starts a new one.
- **Missing folders** show `MissingMark`; their sessions and exited agents don't open (`rowOpenable`) but stay deletable, and Remove worktree stays on a missing worktree's row. A missing plain folder's label neither collapses nor offers "+".

## Folder screen

`/folder?cwd=<absolute path>` (`FolderScreen`, `features/folder/folder-screen.tsx`; `validateSearch` keeps a string `cwd`, and a missing one redirects to `/`) is a folder with no conversation open: a missing folder without a live latest-active conversation, and a folder whose conversation on screen was just deleted (Delete, below). A folder on disk with no conversations doesn't land here when selected: pi starts there.

- **Header**: on desktop the panel's 60px header with the folder's label and New conversation ("New conversation in {label}") for a folder on disk that isn't a container, never for one the overview has never held; the sidebar lists the folder's conversations, none current, its checkout row `aria-current`. No Review toggle (the pane belongs to a conversation). On phones the phone header: back (`PhoneBackButton`) and the folder's name.
- **Body**, one muted line in the transcript column (`max-w-[46rem]`):
  - a folder on disk: "No conversation open in {label}"; nothing starts pi on arrival;
  - a missing folder: "This folder is gone from disk.";
  - a container: "Conversations start in a checkout: main or a linked worktree."
- The folder stays known by its kind and label once the overview drops it (its last conversation deleted): the deletion passes it in the history state (`folder`).

## Delete

`DeleteConversationProvider` (`features/sessions/delete-conversation.tsx`, mounted once in `AppShell` inside `WorktreeActionsProvider`) owns one confirmation dialog; every Delete reaches it through `useDeleteConversation()` (`confirm(target, title)`, `pending(target)`).

- **Where**: the `×` (`DeleteButton`, "Delete {title} ({folder})") on every desktop sidebar row and `/sessions` row (a session held by an agent deletes that agent's conversation), the desktop ⋮ menu's and the phone session sheet's Delete conversation.
- **Dialog**: "Delete {title}?", "It moves to the Trash, and pi stops if it's running.", Cancel (outline) and Delete (destructive); dismissible. Asked for every conversation, live, exited or session.
- **Request**: `deleteSession(file)` (`DELETE /api/sessions`, which closes the agents holding the file, [`08-delete-sessions.md`](08-delete-sessions.md)); an agent without a session file yet (F8) is closed (`DELETE /api/agents/:id`), there being nothing on disk. Then `registry.drop` and the `sessions` and `projects` queries are invalidated. Failures toast with the server's message; success shows nothing.
- **The conversation on screen**: deleting it navigates to `/folder?cwd=<its cwd>` in place of the conversation's history entry (so back doesn't return to it), so no other conversation restarts or resumes; a container folder left without conversations navigates to `/`.
- A `×` is disabled with a spinner while its own request runs.

## Keyboard

[`10-keyboard.md`](10-keyboard.md)'s keymap and command ids stay; `ShellCommands` (`features/keyboard/shell-commands.tsx`) computes the lists when a command runs:

- **⌘K ] / ⌘K [** step through the current folder's conversations in the sidebar's order (`folderOf(overviewGroups(live), currentFolder).rows`, the latest-active first) without those that don't open, wrapping at both ends; from `/folder`, ] opens the first and [ the last. Opening one is selecting it: a past session resumes and an exited agent restarts (`useOpenConversation`), spawning pi. Without a current folder they do nothing.
- **⌘K 1–9** (and ⌘1–9 in the Chrome app window) open the live conversations' positions, `activeRows(overviewGroups(live))[n − 1]`, the collapsed strip's numbers.
- ⌘K C opens the project picker, ⌘K B and ⌘B toggle the sidebar, ⌘K H the help screen.

## Project picker

`ProjectPicker` (`features/catalog/project-picker.tsx`) keeps its rows and path field, each starting a conversation (`POST /api/agents { cwd }`); it opens, titled "New conversation", from the sidebar's and the strip's New conversation, ⌘K C, the desktop `/`, and the phone inbox's New conversation and composer pill. A container picked by any of them (a recent project with `layout.role === "container"`, the path field, a suggestion) gets the server's `container_folder`: the picker shows `toast.warning("{container} is a repo's container folder; opening its main checkout, {main}")` and runs `POST /api/agents { cwd: details.main }`, then closes and navigates as usual. A `container_folder` without `main` shows the error inline, as other open errors.

## Lost and accepted

- **Elapsed run time**: the desktop header shows "Working" without a timer; the live-status row's timer, tool rows' durations and the phone session sheet's "Working · 2m 13s" stay ([`09-ui-overhaul.md`](09-ui-overhaul.md)).
- **Stopping pi**: Stop run (the composer's Stop, Esc, the ⋮ menu, the session sheet) aborts the run, not pi; pi runs until the conversation is deleted, its worktree goes through Remove worktree, the server shuts down or the idle sweep closes it after 7 days without activity (`IDLE_AFTER_MS`, `agents/idle-sweep.ts`; F9). An exited agent stays in the registry until restarted, deleted or swept.

## Tests

- **Protocol**: `container_folder`'s status (`index.test.ts`).
- **Server**: `agents/agent-manager.test.ts`: `open` on a container answers `container_folder` with `main` (both container rules: `main` and `master`); `open` on a main checkout, a linked worktree and a plain folder is unaffected; `openSession` of a container session and `restart` of a container agent succeed. `agents/lifecycle.test.ts`: `POST /api/agents { cwd: <container> }` → 400 with the envelope's `main`.
- **Web**: `sidebar.test.tsx` (checkout rows over their conversations, selection by latest-active kind and of a folder without conversations, legacy container rows, missing folders, "+", Pin, New worktree, Remove worktree); `folder-screen.test.tsx` (the three bodies, New conversation only for a folder on disk, nothing started on arrival, deleting the conversation on screen landing there or on `/` for an emptied container); `shell-commands.test.tsx` ([ and ] over the current folder in the sidebar's order); `catalog.test.tsx` (the picker's container redirect: toast, `POST` of `main`).
