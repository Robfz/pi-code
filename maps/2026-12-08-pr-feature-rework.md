---
type: pi-map
---
# pi-code — PR feature rework: decision map

Reworks or scraps the PR feature from [2026-11-02-pr-review.md](2026-11-02-pr-review.md) and [../2026-11-09-pr-guide.md](../2026-11-09-pr-guide.md).

## Frame

- [goal] I can review PRs in a dedicated pane
- [non-goal] Threads, CI status, approve/request changes in the pane — the user asks the agent or uses the browser
- [non-goal] PR guide (sections, hunk claiming, reviewed marks) — user is ditching it
- [limit] under one day of agent implementation, starting from a complete map

## Branches

- [settled] "Review" means reading the PR's title, description and diff, then discussing the delta with the agent — user's definition
- [settled] Several PRs can be open at once, one tab per PR — the user's reading of "dedicated pane"
- [settled] A PR review almost always involves an agent conversation — user: "mostly always"
- [settled] Scrap the guide end to end — non-goal; the user is ditching it
- [settled] PR tabs live in the right-hand review pane — user
- [settled] Each conversation has its own set of open PRs (many per conversation) — user
- [settled] PRs are always read-only; to change one, the user checks out its branch in the conversation worktree themselves — user
- [settled] PR files come from pinned refs, with no checkout — references already work, read-only by construction, cheap per PR, fits the limit
- [settled] PR tabs share one strip with Changes/Files/Tree — user
- [settled] A PR is opened via `#<number>` in text, highlighted and linked like `@path` refs — user
- [settled] Sending a message containing `#<number>` opens that PR's tab (the composer calls the open route); the message goes as written — user
- [settled] Clicking `#<number>` in a user or agent message opens the tab — user
- [settled] Kill `/pr`, the ⌘J R Review PR dialog (and its `pr-<N>` worktree flow) and the Home button — user
- [settled] pi-code sends the agent no PR context; a `pi-code-prs` skill shipped by the extension (`resources_discover`) tells it how to read `#N` PRs with `gh`/`git` — user: prompt expansion was too much complexity; the agent acts on the user's message
- [settled] A sent `#<number>` that isn't a PR goes through as plain text, with no tab — user: the agent decides what to do with it
- [settled] The agent reads PRs live and may see a newer head than the tab's pin; Outdated shows when — accepted, user
- [settled] Clicking `#<number>` opens the tab, adding the PR to the set — user
- [settled] A PR tab shows the title, the description rendered as Markdown, and the diff using today's PR diff rendering — user
- [settled] Closing a PR's tab removes it from the conversation's set and tells the agent nothing — user; the agent never gets anything automatically
- [settled] The set survives reloads and server restarts — user
- [settled] `#<number>` matches anywhere, with no rule on what precedes it — user doesn't write "#1"-style prose
- [settled] Store the sets server-side by reshaping `prs.json` to map each session file to a list of PRs, dropping the fields only the update message and the guide use (the remote head behind Outdated stays) — user asked for the simplest: the store, live stream, pruning and ref sync already exist, and ref cleanup needs a server-side record anyway
- [settled] `#<number>` matching has two exceptions: numbers above 2^31−1, and `#N` inside an `@path` line reference — user; both would produce wrong links
- [settled] The "PR" mode in Changes goes — user
- [settled] Keep polling with Outdated/Refresh, adapted to several PRs per conversation and made cheaper — user
- [settled] One batched `git ls-remote` per conversation covers its whole set, on today's triggers (conversation opened; after agent turns, throttled to 30 s) — user
- [settled] Refresh re-pins the PR and updates its tab only; the agent gets nothing, so the update message goes — user
- [settled] The per-conversation sidebar `#N` chip goes — user: a chip belongs on worktrees with open PRs instead
- [deferred] A `#N` chip on worktrees with open PRs — user's call
- [deferred] Restoring which tab was active after a reload — the goal needs the set to persist, not the focus (my call)
- [deferred] `#` autocomplete in the composer with open and merged PRs from the remote — the goal is met by typing the number; no composer autocomplete exists to build on (my call; user asked for it, pull back by naming)
- [deferred] Tabs for arbitrary read-only files — the goal needs PR files, not general file tabs (my call; user can pull back)
- [deferred] Phone layout for PR tabs — the goal doesn't need phone (my call)
- [deferred] Cleanup of orphaned PR data (prs.json, guide files, hidden refs, pr-<N> worktrees) — the goal doesn't need it (my call)
- [settled] Fork and tree navigation are allowed with open PRs; the refusal goes — user; no technical blocker
- F1 Today PR review is a Guide tab plus a third Changes mode inside the conversation's review pane; `/pr` or ⌘J R creates a `pr-<N>` worktree and an agent conversation
- F2 The feature is ~4.1k src LOC (~2.9k server), ~5.1k test LOC and ~0.5k in shared files; the UI shows no threads or checks
- F3 Desktop layout is sidebar | conversation | review pane (Guide/Changes/Files/Tree tabs) | rail; this is the only tab strip, one conversation is rendered per route, and the Files tab shows one file at a time
- F4 The Review PR dialog (URL → `pr-<N>` worktree) came from the guide map but doesn't use the guide; `/pr` works in any checkout via pinned refs, no worktree needed
- F5 `/pr` fetches `pull/N/head` and pins hidden refs in the conversation's repo; the agent reads PR files with `git show <sha>:path` and the file viewer takes a `rev`. A temp worktree would let the agent use plain read/rg on a path instead
- F6 Pinned refs: built and tested, no cleanup, no checkout cost; `@sha:path:N` opens in the viewer. Temp checkout: agent uses read/grep on paths; guide-job's `<gitdir>/pi-code-guide/` worktree is prior art (hidden from listings, needs cleanup, 60 s add timeout, LFS/hooks skipped); the viewer rejects paths outside the cwd
- F7 Nothing parses `#` today; the composer has no autocomplete (`@` refs come from line selection); `#12` isn't a CommonMark heading, but prose like `#1 priority` would match without a boundary rule
- F8 GitHub issues and PRs share one numbering, so `#12` can be an issue; `pull/N/head` exists on `origin` for fork PRs too, so only issues and missing numbers fail
- F9 Today `<dataDir>/prs.json` maps each session file to one PR (plus server-only fields for refresh and the guide), streams to every client, drops entries whose session file is gone, and syncs the hidden refs to match; a ref is deleted once no entry pins it. Review UI state (pane open, tab) lives in localStorage
- F10 Today the server polls when a conversation is opened, and after agent turns at most every 30 s, with one `git ls-remote origin refs/pull/N/head` per conversation. `ls-remote` takes several refs in one call, so one network round trip can cover a conversation's whole set. Refresh's update message ends with a request ("Tell me briefly what changed."), like the `<pr>` block's dropped one
- F11 After a Refresh the tab shows new pins while the agent's `<pr>` block has the old ones; re-sending `#<number>` for an open PR does nothing
