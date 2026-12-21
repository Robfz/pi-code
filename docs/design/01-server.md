# Server design

Hono on Node (latest LTS via mise). One process, started by hand. Source: `packages/server`.

```
src/
  main.ts            config, listeners, graceful shutdown
  http/              Hono app: middleware (host/origin guards), routes, the live stream, static SPA
  agents/            AgentHost (process + RPC client), AgentManager, event pipeline, event log, idle sweep
  live/              StreamHub: shared inputs of the live stream
  catalog/           projects, sessions, path autocomplete, session watcher, repo layouts, session deletion
  git/               diff + status, folder branches, branch list, project files, worktree create/remove
  push/              VAPID keys, subscriptions, triggers
  curator/           curator proxy listener
  store/             small JSON files in the data dir
```

## Configuration

| Setting | Default | Notes |
|---|---|---|
| `PI_CODE_PORT` | `4180` | Main listener, `127.0.0.1` only |
| `PI_CODE_CURATOR_PORT` | `4181` | Curator proxy listener, `127.0.0.1` only |
| `PI_CODE_HOSTNAME` | required | Tailnet hostname, e.g. `mac.tail1234.ts.net`; used for the Host allowlist and origin checks |
| `PI_CODE_PI_BIN` | `pi` on `PATH` | pi executable |
| `PI_CODE_DATA_DIR` | `~/.config/pi-code` | VAPID keys, push subscriptions |
| `PI_AGENT_DIR` | `~/.pi/agent` | Sessions, trust.json; read-only except session deletion and worktree removal, which delete session files |

Tailscale setup (documented in the README, not automated):

```
tailscale serve --bg --https=443  http://127.0.0.1:4180
tailscale serve --bg --https=8443 http://127.0.0.1:4181
```

## Agents

### AgentHost — one pi process

Spawns:

```
pi --mode rpc --extension <pi-code extension path> [--session <file>]
```

with `cwd` = the project directory and `PI_CODE_TRUST=yes|no` in the environment when the user just made a trust decision (see Project trust). Without `--session`, pi starts a new session in that cwd.

Responsibilities:

- **Framing.** Read stdout as UTF-8 and split on `\n` only (strip a trailing `\r`). Never use `readline`: it also splits on U+2028/U+2029, which are valid inside JSON strings. Write one JSON object + `\n` per command, honoring stdin backpressure.
- **Correlation.** Every command gets an `id`; a map of pending promises resolves on the matching `response`. `extension_ui_response` is the exception: pi sends no response, so it is written without a pending entry. `parse` errors (no id) are logged.
- **Routing.** stdout records are `response` → pending map; `extension_ui_request` → pipeline; everything else is a session event → pipeline.
- **stderr** is diagnostics only: kept in a bounded tail (last 200 lines) exposed on crash.
- **Lifecycle.** `status: awaiting_trust | starting | ready | exited`. The agent is registered before spawn; its pipeline runs from spawn; it becomes ready after the first successful `get_state`. On unexpected exit, the agent becomes `exited` with `exitCode` and stderr tail; it stays listed so the client can restart it (respawn with `--session <last file>`) until it is closed (by the user or the idle sweep). Closing: end stdin (pi disposes and exits), SIGTERM after 5 s, SIGKILL after 10 s.

The pi-code extension path resolves to `packages/pi-extension/src/index.ts` (pi loads TypeScript extensions directly).

### AgentManager — the registry

- `agents: Map<agentId, Agent>` and `owners: Map<sessionFile, agentId>`.
- `open({ cwd })` → new agent, new session.
- `open({ sessionFile })` → if already owned, return the existing agent; else spawn with `--session` and `cwd` read from the session header.
- `close(agentId)` → stop process, drop ownership (`DELETE /api/agents/:id`, the idle sweep, session deletion and worktree removal).
- Each agent's cwd is classified once at creation (`layoutOf`); `AgentInfo.layout` carries it.
- Emits `agent` on every `AgentInfo` change and `closed` when an agent is removed; the StreamHub turns them into frames.
- After any command that can change the session (`new_session`, `switch_session`, `fork`, `clone`), refresh `get_state` and update `owners`. In-place tree navigation keeps the session file and only syncs entries (see Event pipeline). A `switch_session` to a file owned by another agent is rejected before reaching pi (`409`).
- `cwd` must resolve inside `$HOME` (realpath), else `400`.
- **Restarts.** The registry is mirrored to `<dataDir>/agents.json` (`store/open-agents.ts`), one `{ id, cwd, sessionFile? }` per agent, exited ones included: written when an agent is added, when one is closed, and when an agent's `sessionFile` becomes known or changes. Shutdown (`closeAll`) stops pi but leaves the agents registered, so the entries stay and clients get no `agent_closed`; a `close` already under way still removes its agent. At boot, before the HTTP server listens (so the first baseline lists them), `restore` reopens each entry under its id: `--session <sessionFile>` when it has one, else a new session in `cwd`. A restored agent whose cwd still needs a trust decision is `awaiting_trust` again, without a new push notification: the user got one before the restart. pi reports a new session's file at once but writes it only with the first message, so a `.jsonl` session file that doesn't exist in a directory that does is reopened with `--session` too, and pi starts the session at that path. An entry whose session file (or that directory) or cwd is gone, that repeats an id or a session file, or that fails to open is logged and skipped, and the file is rewritten to match the registry; a missing or unreadable file reads as empty. A run in flight dies with the server, like pi; what pi saved stays in the session file. Agent ids are thus stable across restarts, and so is everything clients key by them (drafts, review state). What isn't: a restored agent has a new `startedAt` (which also restarts its idle-sweep clock, see the idle sweep) and a new event log whose `seq` starts again from 1, so a stream cursor from before the restart can name an event of the new log; clients must refetch an opened agent whose `startedAt` changed instead of replaying from their cursor ([`02-api-contract.md`](02-api-contract.md), Live stream).

### Project trust

RPC mode can't prompt for trust (`docs/spikes/e1-e2.md`), so the server decides whether to ask before spawning:

1. **Protected resources?** Any of `.pi/settings.json`, `.pi/extensions`, `.pi/skills`, `.pi/prompts`, `.pi/themes`, `.pi/SYSTEM.md`, `.pi/APPEND_SYSTEM.md` in the cwd, or `.agents/skills` in the cwd or an ancestor (excluding `~/.agents/skills`). Mirrors pi's `hasTrustRequiringProjectResources`; re-check on pi upgrades.
2. **Saved decision?** The closest entry for the cwd's realpath or a parent in `~/.pi/agent/trust.json` (read-only).
3. Resources and no saved decision → the agent is created with `status: "awaiting_trust"` and attention `input` (push notification). The client answers with `POST /api/agents/:id/trust`; the server then spawns pi with `PI_CODE_TRUST=yes|no`, and the pi-code extension returns it with `remember: true`, so pi saves it to `trust.json`.
4. Otherwise → spawn immediately without the variable.

### Event pipeline

All records from one agent flow through a single **sequential** async queue, so side effects (entry syncs) never reorder events. For each record:

1. **Side effects** (may await pi) produce the list of server events to publish:
   - `message_end`, `entry_appended`, `agent_settled`, and every non-query command response (many commands create entries without an event: names, model/thinking changes, labels, `bash`) → `get_entries { since: lastEntryId }` → emit `entries_appended { entries, leafId }` when non-empty. If the returned `leafId` is not the last appended entry, or `since` is unknown, fall back to a full `get_entries` and emit `transcript_reset`.
   - `compaction_end`, and completion of `new_session` / `switch_session` / `fork` / `clone` → full `get_entries` + `get_state` → `transcript_reset`.
   - Completion of tree navigation (pi emits no event for it) → `get_entries { since: lastEntryId }` → one `entries_appended { entries, leafId }` carrying the moved leaf, which may be any known entry, with `entries` empty or holding the new `branch_summary`; nothing when the leaf didn't move. Then `stats`, every time (pi's context usage covers the active branch, and a sync queued while pi navigated, e.g. on an `entry_appended`, may already have published the move). If the returned `leafId` is neither a known nor a returned entry, or `since` is unknown, fall back to `transcript_reset` + `stats`.
   - `tool_execution_update|end` whose `details.curatorUrl` is set → register the curator session with the curator proxy and emit `curator { toolCallId, url }`.
   - `agent_settled`, dialog `extension_ui_request`, run failure → notification triggers (see Push).
   - `turn_end` → `get_session_stats` → emit `stats`; refresh git status (debounced) → emit `git_status`, changed or not (see Git).
   - `bash` completion → emit `bash_done`, then sync entries (the `bashExecution` entry has no `message_end`); refresh git status as after `turn_end`.
2. **Publish**, synchronously per event: assign the next `seq`, reduce into `LiveState` with the shared reducer (`@pi-code/protocol`), update the cached transcript/state, append to the event log, fan out to the log's subscribers (live-stream connections that opened the agent). Nothing awaits inside this step, so state and `seq` always advance together.

`message_update` deltas are forwarded as-is (pi already strips cumulative partials on the wire).

### Event log

A buffer of the last events per agent, each `{ seq, event }` with the event's JSON, serialised once for the size bound and every live-stream connection. It keeps at most 10,000 events and 32 MB of JSON, evicting the oldest, so a long bash run's output snapshots can't grow it without bound. `seq` is per-agent and monotonic while the agent's `startedAt` stays the same within one server process: an agent restored by a server restart starts a new log (see AgentManager, "Restarts"). Replay from a live-stream cursor (from `open=` or `Last-Event-ID`) succeeds if `seq + 1` is still in the buffer (or the cursor is caught up); otherwise that agent gets a `resync` frame. When the agent is removed, the log closes and its subscribers stop.

### Snapshot

`GET /api/agents/:id/snapshot` returns `{ agent, state, transcript, live, seq }` where `transcript` is the server's cached entry list (kept current by the pipeline), `live` the reducer state, and `seq` the last event's seq. Built synchronously from memory, so it always reflects exactly the events up to `seq`. It has no side effects; in particular it leaves attention as it is.

## Live stream

`GET /api/stream` (contract in `02-api-contract.md`, design in [`05-desktop.md`](05-desktop.md)): one SSE connection per browser tab. `http/stream.ts` parses the cursors, replays and subscribes to each opened agent's event log in one synchronous block, writes `retry:`, the baseline, then each opened agent's replay (or `resync`) as separate writes, and drains a per-connection frame queue of live frames to the socket with pings. `live/stream-hub.ts` (**StreamHub**) owns the inputs every connection shares: the manager's `agent` / `closed` events, the session list, the folder branch map, the sidebar state (pins and collapsed groups, `store/sidebar-state.ts`, persisted to `<dataDir>/sidebar.json`) and the conversations' open PRs (`store/pr-store.ts`, persisted to `<dataDir>/prs.json`, [`10-pr-review.md`](10-pr-review.md)), kept in memory so a baseline needs no I/O.

- **Session watcher** (`catalog/watcher.ts`): `fs.watch` on pi's sessions dir, recursive, TUI sessions included. Changes that can affect the listing (project dirs, their `.jsonl` files) trigger a rescan (trailing throttle, 500 ms; one rescan at a time, changes during one coalescing into a single follow-up); the hub broadcasts `catalog` when the session list differs.
- **Folder branches** (`git/branches.ts`): for each cwd with a live agent, the git dir is resolved once (worktree `.git` files included), watched non-recursively, and `HEAD` re-read on every event; changes go out as `branch` frames.
- **Idle sweep** (`agents/idle-sweep.ts`): hourly, refreshes the catalog and closes every non-streaming agent, exited included, whose activity (the later of `startedAt` and its session's last entry) is at least 7 days old (`IDLE_AFTER_MS`), pending dialogs included. Restored agents get a new `startedAt`, so an agent with no newer session entry is swept 7 days after the last server restart at the earliest.

### Commands

`POST /api/agents/:id/rpc` forwards a pi `RpcCommand` (allowlisted, see the API contract) and returns pi's `RpcResponse.data`. The server:

- Rejects `prompt` while a run is active unless `streamingBehavior` is set (pi would reject it too; failing early gives a clear error).
- Serializes session-changing commands per agent.
- After state-mutating commands (`set_model`, `cycle_model`, `set_thinking_level`, `cycle_thinking_level`, queue modes, auto compaction/retry, `set_session_name`) refreshes `get_state` and emits `state`.
- Runs `bash` without holding the HTTP request: returns `202 { id }`, streams pi's `bash_execution_update` as `bash_output`, emits `bash_done` with the result.
- Filters `pi-code-*` commands out of `get_commands` results.
- Never forwards `export_html` (writes files on the host; not in scope).

Dialog answers go through `POST /api/agents/:id/ui-responses`, written to pi as `extension_ui_response`, and remove the request from live state. Dialogs sent with a `timeout` get an `expiresAt`. pi resolves them itself on expiry without any event, so the server schedules a timer that removes the dialog, clears `input` attention and publishes `ui_resolved`.

## Catalog

Read-only over `~/.pi/agent/sessions`, parsing the documented session format; session deletion and worktree removal are the only writes (see Session deletion and Worktrees).

- **Session summary** per file: header (`id`, `cwd`, `timestamp`, `parentSession`), latest `session_info` name, first user message text (truncated to 200 chars), last entry timestamp, file mtime, `ownedBy` (agentId if open in the web). Cached per file with the parse state at the bytes read: an unchanged `(inode, mtime, size)` is reused, a grown file whose last bytes read are still in place has only its appended bytes parsed (pi appends to session files), anything else is parsed again in full (shrunk, replaced, or rewritten in place, as pi's format migration does).
- **Search** — `GET /api/sessions?q=`: case-insensitive substring match on the session's `cwd` path and name, over all sessions whatever their age.
- **Projects** = distinct header `cwd`s, sorted by most recent session activity, with session counts. Directory names are not trusted (lossy); only header `cwd`s are used.
- **Layout** (`catalog/layout.ts`, [`06-worktrees.md`](06-worktrees.md)): each scan classifies every distinct header `cwd` from files only (`layoutOf`: container, main checkout, linked or missing worktree of a layout repo: `<repo>/main`, or `<repo>` beside `<repo>.worktrees`) and sets `layout` on the session and project summaries.
- **Path autocomplete** — `GET /api/fs/dirs?prefix=~/De`: expands `~`, lists directories only, requires the realpath to stay inside `$HOME`, hides dot-directories unless the typed segment starts with `.`, returns at most 50 entries, and flags which are git repos and which have pi sessions.

## Git

`runGit` (`git/git.ts`) runs `git` with no shell, `GIT_TERMINAL_PROMPT=0` and a 10 s timeout by default. Everything runs in the agent's cwd. Diffs and project files are scoped to it, so a conversation in a subfolder of a repo sees only that subtree's changes and files; the status covers the whole repo. The review routes (`http/review-routes.ts`, mounted at `/api/agents`) are specified in [`07-code-review.md`](07-code-review.md), "Server".

- **Diff** (explicit action, `gitDiff`): tracked diffs use `--relative` (cwd-relative paths, changes outside the cwd left out); untracked files come from `git ls-files --others --exclude-standard` run in the cwd, each rendered as a new-file patch (`git diff --no-index /dev/null <file>`); blob lookups use `<rev>:./<path>`. Two modes:
  - **Uncommitted** (default): `HEAD` to the working tree, plus untracked files. Empty repo (no HEAD) → diff against the empty tree.
  - **Branch** (`base=<branch>`: `origin/<base>` if it exists, else the local branch, checked with `git show-ref --verify`): from `merge-base(<base>, HEAD)` to `HEAD`, or with `uncommitted=1` to the working tree plus untracked files. An unknown base, a repo without commits or unrelated histories → `400 invalid_body`.

  Returns `{ files, oldRev?, newRev? }` (short shas of the old side and, when it is `HEAD`, the new side), per file `{ path, oldPath?, status, patch, binary, tooLarge, worktreeChanged? }`. `worktreeChanged` marks files whose working copy differs from `HEAD` when the new side is `HEAD`. Files over 1 MB are listed without patch, measured as blob sizes when the new side is `HEAD`. Non-repo → `404 not_a_git_repo`.
- **Branches** (`listBranches`, `git/refs.ts`): local and `origin` branches (without `origin/`, once each), most recent commit first, and the default branch (`origin/HEAD`'s branch if listed, else `main`, else `master`, else `null`).
- **Fetch** (`fetchOrigin`, `git/refs.ts`, explicit action): `git fetch origin` in the cwd, 60 s timeout, ssh in batch mode; failures → `502 git_failed`.
- **Files** (`git/files.ts`): `searchFiles` fuzzy-matches (`fuzzysort`, basename matches first, at most 10) the tracked and untracked, non-ignored files of the cwd (outside a work tree, a capped walk of the cwd that skips heavy folders such as `node_modules`), listed on every request; `readProjectFile` reads a working-tree file confined to the cwd's realpath, with the diff's 1 MB and binary limits. Missing or not a regular file → `404 file_not_found`.
- **Status** (status bar): `git rev-parse --abbrev-ref HEAD` + `git status --porcelain=v1 -uno` + `git config --get remote.origin.url` → `{ branch, dirty, repo }`, `repo` the `owner/name` of a GitHub `origin` (absent otherwise; it links PR URLs in replies, [`10-pr-review.md`](10-pr-review.md)). Refreshed 2 s after `turn_end` and after a `bash` command; `git_status` is published after every such refresh, changed or not, because it is also the web client's signal to refetch the review panel. The startup read publishes only when the status differs.

## Worktrees

`POST` / `DELETE /api/worktrees` (`http/worktrees-routes.ts`, `git/worktrees.ts`; design in [`06-worktrees.md`](06-worktrees.md)) work only in layout repos (`<repo>/main`, or `<repo>` beside `<repo>.worktrees`), with paths canonicalized inside `$HOME` (`canonicalPath`, `paths.ts`).

- **Create**: validate name, branch and base, refuse an existing folder or branch, `git fetch origin` (non-interactive ssh), `git worktree add -b <branch> <worktrees>/<name> <base>` (`RepoLayout.worktrees`: the container, or `<repo>.worktrees`) (default `origin/main`, else `origin/master`), then `manager.open({ cwd })`. `fetch` and `worktree add` time out after 60 s.
- **Remove**: without `force`, refuse uncommitted changes, untracked files or submodules (`worktree_dirty`); close the agents inside the worktree; `git worktree remove [--force]` from the main checkout (10 min timeout; a missing folder's record is pruned), keeping the branch; delete the sessions whose header `cwd` is inside it (`trash`, else `unlink`; `catalog/session-files.ts`); refresh the catalog.

## Session deletion

`DELETE /api/sessions { file }` (`http/sessions-routes.ts`; design in [`08-delete-sessions.md`](08-delete-sessions.md)) closes every agent, exited ones included, whose `sessionFile` is the file's realpath, then deletes the file through `deleteSessionFiles` only if `SessionCatalog.sessions()` lists it (`trash`, else `unlink`). An existing unlisted file is kept (`400 session_not_listed`); a missing one answers `204`. The catalog is refreshed, failures included. With worktree removal, it is one of pi-code's two writes to pi's agent dir.

## Push

- VAPID keys generated on first run, stored in `DATA_DIR/vapid.json`. Subscriptions in `DATA_DIR/push-subscriptions.json`, keyed by endpoint; removed on `404/410` from the push service.
- Uses the `web-push` library; TTL 1 h; urgency `high` for dialogs, `normal` otherwise.
- **Attention.** Each agent has `attention: none | finished | failed | input`. Set by the triggers below; `POST /ack` (the web client acks the conversation on screen) clears `finished` and `failed`, but leaves `input` while a dialog or the trust prompt is pending; `input` clears when the last pending dialog is answered or times out, the trust prompt is answered, or pi exits. Fetching a snapshot leaves it unchanged. The push payload carries the total count of agents needing attention for the badge.
- **Triggers:**

| Trigger | Detection | Payload |
|---|---|---|
| Run finished | `agent_settled` after a run whose last assistant message has `stopReason` `stop` / `length` | title: session name or project; body: last assistant text (first 140 chars) |
| Run failed | `agent_settled` after a run whose last assistant `stopReason` is `error` (retries exhausted) | body: `errorMessage` |
| Input needed | `extension_ui_request` with method `select` / `confirm` / `input` / `editor` | body: dialog title |

User aborts (`stopReason: aborted`) notify nothing. Payload: `{ kind, agentId, title, body, badge, url: "/agents/<id>" }`.

## Curator proxy

The pi-web-access search curator starts a server on `127.0.0.1:<random port>` and serves a page with root-relative URLs (`/events`, `/submit`, …) authenticated by a `session` token (query string on GETs, JSON body on POSTs).

- The pipeline extracts `port` and `token` from `details.curatorUrl` and registers `token → port` (expires with the curator's own lifetime, or 30 min).
- The curator listener (`127.0.0.1:4181`, same Host guard) routes each request by token: from the `session` query parameter, else from a `pi_code_curator` cookie set (HttpOnly, SameSite=Strict, Secure) when the page is first loaded. Unknown token → `404`.
- Proxies to `http://127.0.0.1:<port>` preserving path and query, streaming responses (SSE included).
- The client receives `curatorProxyUrl = https://<hostname>:8443/?session=<token>` and opens it in a new tab.

## Static SPA

Serves `packages/web/dist` with long-cache hashed assets, `index.html` fallback for client routes, `no-cache` for `index.html`, `sw.js` and `manifest.webmanifest`. The web build writes brotli and gzip copies of its text files (`scripts/compress-dist.ts`); a client accepting one gets it (`Content-Encoding`, `Vary: Accept-Encoding`): the one with the highest `q`, brotli on a tie.

JSON responses under `/api` are gzipped for clients that accept it; `GET /api/stream` (`text/event-stream`) never is, since a compressor would hold its frames back.

## Shutdown

SIGINT/SIGTERM → stop accepting requests, the session watcher and the idle sweep → stop every agent (end stdin, same escalation as `close`) in parallel, keeping them registered and in `agents.json` for the next boot (see AgentManager, "Restarts") → close the branch watches and remaining connections → exit.
