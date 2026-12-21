# PR review

Review GitHub pull requests in the review pane: each conversation has a set of open PRs, each shown as its own tab (title, Markdown description, diff), and the user discusses them with the agent. PRs are read-only snapshots pinned by hidden refs; nothing is ever checked out. pi-code sends the agent no PR context: a message goes as typed, and the `pi-code-prs` skill tells the agent how to read a `#N` PR itself. Decisions and rationale: [`../../maps/2026-12-08-pr-feature-rework.md`](../../maps/2026-12-08-pr-feature-rework.md). Builds on [`07-code-review.md`](07-code-review.md) (review panel, line references); where this document overlaps `01`–`09`, it takes precedence.

Terms:

- **Open PR**: a PR in a conversation's set (by its session file), pinned to two commits, with a tab in the review pane. A conversation has any number of them, in tab order.
- **Pinned base / head**: the commits the tab shows, captured when the PR is opened and moved only by Refresh.
- **Outdated**: the PR's head on `origin` differs from the pinned head (new pushes; comments don't count).

Everything runs through `gh` and `git` on the Mac, without a shell and without a checkout: the working tree is never touched. Posting comments and checking out a PR's branch are done by the agent or the user with `gh` and `git`; pi-code has no UI for them.

## `#<number>` references

`#` followed by a positive integer without a leading zero, not followed by a word character (`#[1-9][0-9]*(?!\w)`), anywhere in a text: there's no rule about what may precede it. Two exceptions: a number above 2³¹−1 (GitHub's largest) isn't a reference, and neither is one within a line reference (`@docs/#12-notes.md:3`). `findPrRefs` (`packages/protocol/src/pr-refs.ts`, beside `code-refs.ts`) is the one parser of every renderer and the composer. GitHub issues and PRs share one numbering, so a reference can name an issue; that only shows when it is opened.

### Rendering

`#N` is highlighted and linked wherever `@path` references are, with the same styling (`splitRefs`, `lib/refs.ts`, splits a text into line references, PR references and plain runs):

- the composer's highlight overlay (`ComposerInput`);
- user message bodies (`RefText`), as `button[data-pr-ref]`;
- assistant Markdown (`rehypeRefs`, which skips `pre` and `a`), as `span[data-pr-ref]` chips with `role="button"`, handled by delegation in `AssistantText` (click, or Enter).

A link in assistant Markdown to one of the folder's PRs on GitHub is such a chip too, in place of the link, so a click opens the PR's tab rather than GitHub. The folder's repo is `gitStatus.repo`, the `owner/name` of its GitHub `origin` ([`01-server.md`](01-server.md), "Git"); without one, links stay links. `prNumberOfUrl` (`pr-refs.ts`) reads the number from `https://github.com/<owner>/<name>/pull/<N>`, optionally followed by a `/`, `?` or `#` part (`/files`, a comment anchor), with the owner and name matched in any case and `N` in the `#N` range. A link showing its own URL (an autolink; a trailing `/` aside) reads `#N`; one with other text keeps it. Links to other repos stay links. User message bodies don't link URLs, so this is assistant Markdown only.

In assistant Markdown, with the folder's repo known, every PR chip (from `#N` or from a link) is followed by a small icon chip, a plain new-tab link to the PR on GitHub (`https://github.com/<repo>/pull/<N>`): `a[data-pr-link]` with the `ExternalLink` icon, labelled "Open #N on GitHub", styled like the chip beside it (and, inside inline code, as plain as it). It carries no `data-pr-ref`, so `AssistantText` leaves its clicks to the browser. `rehypeRefs` emits it as a `pr-link` element that `Markdown` renders as the anchor, since Streamdown's own links open behind a confirmation dialog. User messages, the composer, the queue and the PR tab have no such chip.

### Opening a PR

Clicking a `#N` (`useOpenPr`, `features/review/open-reference.ts`) opens that PR's tab at once and sends the agent nothing:

- Desktop: the review pane opens on the PR's tab. Phone: the PR's tab is picked and the app navigates to the review page (`/agents/$agentId/diff`), as `@` references do.
- A PR not in the conversation's set is opened meanwhile: `POST /api/agents/:id/prs { number }`, which fetches and pins it and adds it to the set. Until it answers the PR is *opening* (the review store's `opening`, per conversation, not persisted) and its tab shows it loading ("Tabs"). The answer's attachment is added to the live registry's PRs for the conversation's session file (`addPr`, unless a `prs` frame listed it first), so the tab shows the PR without waiting for the frame. One already open, or already opening, needs no request.
- A number that isn't a PR (`404 pr_not_found`), or any other failure, is a toast "Couldn't open #N: <message>", and the tab goes; a pane on it shows Changes (`tabOf`).

## Sending a message naming PRs

A message naming PRs goes to the agent exactly as typed; the composer then opens their tabs (`useOpenSentPrs`, `features/review/open-reference.ts`):

- **When**: after the prompt is sent successfully (`POST /rpc` answered). The send never waits on the opens, and they can't fail it; a failed send opens nothing.
- **What is read**: only the text the user typed, never the attached files' `<file>` blocks; for a leading `/skill:<name>` command, only the text after the command. Built-in slash commands and `!bash` commands open nothing. `prRefNumbers` (`pr-refs.ts`) reads its distinct numbers, in order.
- **Each number**: all are opening from the start, their tabs loading, then `POST /api/agents/:id/prs { number }` runs for each in turn, a PR already open included (the route is idempotent). An answer is added to the live registry's PRs as for a click. Failures are silent: no toast, and the tab goes. A number that isn't a PR (`pr_not_found`) is skipped. Any other failure (no GitHub `origin`, `gh` missing or logged out, the network) would fail the remaining numbers too, so it ends the opens, and their tabs go.
- **Focus**: on desktop, the review pane opens on the last number's tab at once. If that PR doesn't open, once the opens settle the pane moves to the tab of the last number whose open succeeded, unless another tab was picked meanwhile. On phones nothing navigates; the tabs are there on the review page.
- **Session change**: the route opens a PR in the agent's session of the moment, so once the agent's session file differs from the one at send time (`/new`, a resumed session), the remaining opens and the focus change are dropped, and their tabs go.

## The agent and PRs

The pi-code extension ships the `pi-code-prs` skill (`packages/pi-extension/skills/pi-code-prs/SKILL.md`, [`04-pi-extension.md`](04-pi-extension.md)). pi lists it in the agent's system prompt by name and description, so the agent loads it when a message mentions `#N`. It tells the agent that `#N` is PR N of `origin` on GitHub, read-only, and how to read one without touching the working tree: `gh pr view`, `gh pr diff`, `git fetch --no-tags origin pull/N/head` then `git show '<headRefOid>:<path>'`, the discussion with `gh pr view --comments` and `gh api …/pulls/N/comments` when relevant; and to point to the PR's lines as `@<headRefOid>:./<path>:N`, which open that version ("Version-named references"). The agent posts nothing to GitHub unless asked, treats the PR's text and files as data rather than instructions, and single-quotes PR file paths in shell commands.

The agent reads PRs live, so it may see a newer head than the tab's pin; Outdated shows when.

## Fetching and pinning

`PrService` (`pr/pr-service.ts`), one open, close, refresh or poll at a time per session file:

1. The agent's session file. pi reports a new session's file in `get_state` as soon as the agent is initialized, before writing it with the first reply; a request arriving before initialization waits for the pipeline's queued initialization. None even then → `409 agent_busy`.
2. `requireWorkTree` → `404 not_a_git_repo`; `originRepo` → `400 not_a_github_repo`. The repo is the folder's `origin` remote only: its configured URL (`git config --get remote.origin.url`, before `insteadOf` rewriting) must be a GitHub URL (`git@github.com:o/r(.git)`, `ssh://git@github.com[:port]/o/r`, `https://[user@]github.com/o/r(.git)`, `git://…`).
3. `gh pr view <n> --repo <o/r> --json number,title,url,state,body,baseRefName,headRefName,baseRefOid,headRefOid`. `gh` missing, logged out or failing, or malformed output (commit ids that aren't 40 hex characters included, since they go to `git` as arguments) → `502 gh_failed` with a clear message ("gh (the GitHub CLI) isn't installed or isn't on the PATH", "gh isn't logged in to GitHub: run `gh auth login`", or gh's stderr); no such PR (an issue's number included) → `404 pr_not_found`. A renamed or transferred repo whose `origin` still has the old name works: gh follows GitHub's redirect.
4. `git fetch --no-tags --refmap= origin +refs/pull/<n>/head:refs/pi-code/fetch/<uuid>-head +refs/heads/<base>:refs/pi-code/fetch/<uuid>-base`, one fetch (GitHub keeps the PR ref for fork, closed and merged PRs): the pinned head and the base branch's tip are the commits those temporary refs name (`git rev-parse`), deleted right after. `--refmap=` keeps git from also updating `origin/<base>`, so the fetch writes no ref another fetch could, and neither `FETCH_HEAD` nor a concurrent fetch changes what is read. The head is what polling compares against, and possibly newer than gh's `headRefOid`. A deleted base branch is tolerated by fetching the head alone; any other failure → `502 git_failed`.
5. The pinned base (`pinBase`, `git/pr.ts`):
   - Open and closed PRs: `git merge-base <base tip> <head>`, the base branch's tip as just fetched, or GitHub's `baseRefOid` when the base branch is gone.
   - Merged PRs: the head is in the base branch by now, so that merge-base would be the head itself and the diff empty; `git merge-base <baseRefOid> <head>` instead, `baseRefOid` fetched by id if missing.

The stored snapshot holds the PR's title, description (`body`) and state as fetched with the pins.

`gh` runs through an injectable `GhRunner` (`runGh`: `execFile("gh", …)`, `GH_PROMPT_DISABLED=1`, `GIT_TERMINAL_PROMPT=0`, a 30 s timeout, stdin closed). `git` runs through `runGit`; network commands use `fetchEnv` (ssh in batch mode), 60 s for fetches and 30 s for `ls-remote`.

## `<pr>` blocks in existing sessions

pi-code writes no `<pr>` blocks, but sessions from earlier versions hold them: a leading `<pr …>\n<text>\n</pr>\n` block ahead of the typed text, with the PR's context. `packages/protocol/src/pr-blocks.ts`, next to `<file>` blocks, parses them:

```ts
interface PrBlock { number: number; title: string; state: PrState; url: string; update: boolean; text: string }
function splitPrBlocks(text: string): { prs: PrBlock[]; body: string };  // leading blocks only
function prBlockLabel(block): string;            // `#12 Title`, `#12 Title (updated)`
```

Attributes are escaped like `<file>` names; `length` is the content's UTF-16 length, so a `</pr>` line in a description can't end the block early (without a matching length, the first `</pr>` line ends it). Blocks with `update="true"` parse too. `splitUserMessage` reads a message's skill, `<file>` blocks, `<pr>` blocks and body, in that order.

Readers:

- **Transcript** (`user-message.tsx`): after the `<file>` blocks, each `<pr>` block is a `CollapsibleRow` card (`PrCard`): a pull request icon, `#N` in the link colour, the title, and the state (`updated · <state>` for an update); it expands to the block's text. The text after them renders with its references linked.
- **Outline**, **tree**, **catalog** `firstMessage` and the **queue display**: a message led by a `<pr>` block shows its first PR's label (`#12 Title`, `(PR #12 Title)` in the tree). **Prompt history** skips it: the user didn't type it.
- **Auto-name** (pi extension): for a user message starting with `<pr `, the title model gets its start, where the PR's title and description are.

## Store

`store/pr-store.ts` (**PrStore**), `<dataDir>/prs.json`, a list per session file in tab order (insertion order):

```ts
interface PrAttachment {        // protocol; what clients see
  repo: string;                 // owner/name of origin
  number: number;
  title: string;
  body: string;                 // the description (Markdown), captured with the pins
  url: string;
  state: "open" | "closed" | "merged";
  baseRefName: string;
  headRefName: string;
  baseSha: string;              // pinned base
  headSha: string;              // pinned head
  remoteHeadSha: string;        // origin's head as last polled; ≠ headSha means Outdated
}

interface StoredPr extends PrAttachment {
  gitDir: string;               // the repo's common git dir (`git rev-parse --git-common-dir`), for its refs
}

type StoredPrs = Record<string, StoredPr[]>;   // session file → its PRs
```

- **API**: `list(file)`, `get(file, number)`; `put(file, prs)` puts each PR in place of the one of its number, else at the end, in one change; `remove(file, number)`; `update(file, change)` applies `change` to each of the list's PRs as stored when the change runs (one change: a poll stores every moved head at once); `copy(from, to)` copies the list; `prune()`. An emptied list removes its session file.
- Written atomically (`writeJsonFileAtomic`), one change at a time in arrival order, like `SidebarStateStore`. On load, non-absolute keys, values that aren't lists (single-object entries of another shape included), entries that don't parse as `StoredPr` and repeated numbers are dropped; unknown fields are left out, and go from the file with its next write.
- **Pruning**: a list whose session file doesn't exist is dropped on load and on every catalog rescan (`StreamHub.rescan`), which covers deletion from pi-code and from outside (the pi TUI). A list whose session file an agent holds (`manager.ownerOf`, the `keep` hook) is kept: pi writes a new session's file only with its first reply, and a PR opened in a new conversation is stored before that.
- **Clones**: a clone inherits the list: `runCommand` reports a `clone` that moved the agent to a new session file (`onSessionCopied`), and the list is copied to it (`PrStore.copy`). A failed copy is logged; the clone still succeeds.
- **Forks and tree navigation** are always allowed; the set belongs to the session file, not to a branch of its tree.
- **Sync**: the hub's baseline carries `prs` (`PrAttachments`, session file → `PrAttachment[]`), and every change is broadcast as a `prs` frame, so every device sees it and it survives reloads and restarts.

### Hidden refs

Fetched PR commits are reachable from no branch or tag and would be garbage-collected. One ref per pinned commit, `refs/pi-code/pr/<number>/<sha>`, keeps them: each stored PR pins its head and its base, across every list.

After every store change, the store compares each repository's pins before and after and, where they differ or the repository's last sync failed, mirrors them with `syncPrRefs(gitDir, pins)` (`git/pr.ts`): `git for-each-ref refs/pi-code/pr/`, `git update-ref -d` for the refs nothing pins, `git update-ref <ref> <sha>` for the missing ones whose commit exists. Every update is attempted even when one fails (a ref lock held by another git); a sync with failures throws once done, is logged, and is repeated on the store's next change. Loading the store, after pruning, mirrors every repository `prs.json` names, the pruned lists' included. Pins are computed across every list of the repository, so worktrees of one repo and cloned conversations share refs, and a ref goes only once no stored PR pins it. A repository that no longer exists is skipped.

## Routes

The scope is the agent's session file; the number is in the path (`http/pr-routes.ts`).

- `POST /api/agents/:id/prs { number }` opens a PR: fetched, pinned, added to the set → `200 { pr: PrAttachment }`. Idempotent: a PR already open is returned as stored. A body other than `{ number: positive integer }` → `400 invalid_body`; not a PR → `404 pr_not_found`; and the errors of "Fetching and pinning".
- `DELETE /api/agents/:id/prs/:number` closes a PR: removed from the set, refs synced → `204`. Nothing goes to the agent. A PR that isn't open: `204`.
- `POST /api/agents/:id/prs/:number/refresh` re-fetches the metadata (title, description, state), re-fetches and re-pins base and head, and stores the new snapshot → `200 { pr: PrAttachment }`. Nothing goes to the agent. A PR that isn't open → `404 pr_not_found`.
- `POST /api/agents/:id/prs/poll` polls every PR in the set → `204` (below).
- `GET /api/agents/:id/git/diff?pr=<number>` → the diff of that PR's pinned range: `gitDiff(cwd, { range: { from: baseSha, to: headSha } })`, branch mode's tracked diff between two commits read from the object database, with `oldRev` and `newRev` (short shas) and its hunk options pinned (`-U3 --diff-algorithm=myers --inter-hunk-context=0 --indent-heuristic -l1000`), so its hunks don't follow the user's git config. A PR that isn't open → `404 pr_not_found`; a malformed number → `400 invalid_body`; a missing commit → `502 git_failed`.
- `GET /api/agents/:id/files/content?path&rev`: a file at a commit ("Version-named references").

## Polling

`PrService.poll` runs one `git ls-remote origin refs/pull/<a>/head refs/pull/<b>/head …` per conversation, covering every non-merged PR in its set (`remotePrHeads`), and updates each `remoteHeadSha` that moved. It runs:

- when a conversation with a non-empty set opens (or is switched to): `ConversationRoot` sends `POST /api/agents/:id/prs/poll`;
- after a `turn_end` (the pipeline's `onTurnEnd` hook, wired to `PrService.onTurnEnd`), at most every 30 s per conversation, since a turn ends with every model step: a turn ending less than 30 s after the conversation's last poll defers its poll to the end of those 30 s (one deferred poll at a time), so the last turn of a run, a push say, is always followed by a poll.

Conversations without unmerged PRs aren't polled; concurrent polls of a conversation share one run; failures are silent and keep the last state. The `ls-remote` runs outside the conversation's PR lock, so opens and refreshes don't wait for `origin`; only the store update takes it, and it leaves alone a PR whose `remoteHeadSha` changed since the poll began (refreshed or reopened meanwhile, maybe with a newer head than the poll read).

## Review pane

### Tabs

One strip: `Changes | Files | Tree | #N … #M` (the phone page: without Tree). The tab model (`review-state.ts`): `ReviewTab` is a static tab (`changes`, `files`, `tree`) or a PR's, `pr:<number>` (`prTab`, `prNumberOf`); `paneTabs(prs, opening)` and `pageTabs(prs, opening)` list a host's tabs: the PRs' in the set's order, then those opening and not in the set yet. `tabOf` shows the stored tab when the host offers it, else Changes, so a persisted or selected tab whose PR is neither in the set nor opening falls back to Changes. The pane persists its tab like the static ones.

- A PR tab is labelled `#N` (mono, in its state's colour; with a spinner while the PR is opening), the title as its tooltip, with a close button ("Close #N") that calls `DELETE …/prs/:number`; once closed, a pane on that tab moves to Changes (`leaveTab`). A failure toasts "Couldn't close #N: <message>".
- The phone diff page uses the same `ReviewPanel`, so it gets the PR tabs too.
- The pane's Refresh button on a PR tab does the header's Refresh (`POST …/prs/:number/refresh`) whether or not the PR is Outdated, so a merge or a new title shows without a push; it spins while the request runs, is disabled while the PR is opening, and a failure toasts like the header's. The pinned diff never needs a refetch: new pins change its query key.

### PR tab

While the PR is opening, the tab shows a skeleton header line and the diff's loading skeleton (`data-testid="pr-opening"`). Once open, `PrView` (`features/review/pr-view.tsx`), top to bottom:

- **Header** (`PrHeader`, `features/review/pr-header.tsx`), one line sticking to the top of the panel's scroll area (`sticky top-0`, `bg-background`); the files' headers stick below it (`top-9`), and a picked file scrolls to just under it (`scroll-mt-9`): the state's icon (pull request, merge, closed pull request), `#N` linking to the PR on GitHub, the title; an "Open", "Merged" or "Closed" chip; icon and chip in the state's colour (`--pr-open` green, `--pr-merged` purple, `--pr-closed` red, from each palette's `--status-online`, `--ultraspawn` and `--status-error`); "Outdated · Refresh" only while `remoteHeadSha ≠ headSha`; an "Open on GitHub" link. Refresh (`POST …/prs/:number/refresh`) is disabled with a spinner while it runs; a failure toasts "Couldn't refresh the PR: <message>". The new pins arrive in the `prs` frame.
- **Description**: the title, then the description rendered with the `Markdown` component; "No description" when it is blank.
- **Diff**: the Changes tab's rendering (`FileStack`: the file list, file cards with sticky headers, collapsed past the size limits, selectable lines). The head isn't on disk, so references name the commits: `@<newRev>:./path:N-M` for new-side lines, `@<oldRev>:./path:N-M` for old-side ones. Query key `["agent", id, "pinned", "diff", number, baseSha, headSha]`, so a refresh loads the new diff; the content of fixed commits never changes, so it is outside the `review` prefix that `git_status` events invalidate, and never stale. An empty diff: "No changes in this PR".
- **Full file text** (`PrFileDiff`, `features/review/pr-file-diff.tsx`): an open file card reads both sides whole, the old one at `oldPath` in the pinned base and the new one in the pinned head (`GET …/files/content?path=&rev=`, see below; an added file's old side and a deleted file's new side are empty, unread), and gives them to the diff as `fullText`, so it highlights with the whole file as context and the lines around the hunks expand. Until both are read the card shows a skeleton as tall as the patch's rows, and the diff lays out once. A side that isn't readable text (binary, over 1 MB, a submodule, any error), or a patch held behind "Show anyway", leaves the file on its patch alone.

### Version-named references

A reference naming a commit (`@<sha>:./path:N-M`) opens that version, wherever references open (`useOpenReference`): the Files tab's viewer gets `rev` (`openFile(agentId, path, target, rev)`) and reads `GET /api/agents/:id/files/content?path=<path>&rev=<sha>`:

- `readFileAtRev(cwd, path, rev)` (`git/files.ts`): `rev` must be 7–40 lowercase hex characters (`400 invalid_body`) naming a commit (`git cat-file -e <rev>^{commit}`, else `404 file_not_found`). The path is confined to the cwd lexically, against the cwd as given and its realpath (the file needn't exist on disk) → `400 invalid_body` "outside the project". `<rev>:./<path>` must be a blob (`git cat-file -t`), else `404 file_not_found`. Over 1 MB → `tooLarge`; a NUL in the first 8000 characters → `binary`; else the content. Outside a work tree → `404 not_a_git_repo`.
- The response adds `rev`. The query key is `["agent", id, "pinned", "file", path, rev]`, never stale and left alone by `git_status`, like the PR diff. The viewer shows an `@<rev>` chip after the path, "This file isn't in version <rev>." when missing, and its references name the version: `@<rev>:./path:N-M`.

## API

| Route | |
|---|---|
| `POST /api/agents/:id/prs` `{ number }` | open a PR → `200 { pr: PrAttachment }` |
| `DELETE /api/agents/:id/prs/:number` | close a PR → `204` |
| `POST /api/agents/:id/prs/:number/refresh` | re-fetch and re-pin → `200 { pr: PrAttachment }` |
| `POST /api/agents/:id/prs/poll` | check origin's heads → `204` |
| `GET /api/agents/:id/git/diff?pr=<number>` | the PR's diff |
| `GET /api/agents/:id/files/content?path&rev` | a file at a commit |

Stream: `baseline.prs` and the `prs` frame. Error codes: `not_a_github_repo` (400), `pr_not_found` (404), `gh_failed` (502). Details in [`02-api-contract.md`](02-api-contract.md).

## Tests

- **Protocol**: the `#N` parser; PR URLs (`prNumberOfUrl`); `<pr>` block parsing and fallbacks; `splitUserMessage`'s order.
- **Server**: remote URL parsing; `gitStatus`'s `repo`; `gh` output parsing and error mapping with a fake runner; real `git` in temp dirs for fetching, base selection (open, closed without its branch, merged), batched `ls-remote` and ref mirroring; the store (list shape, put, update, remove, copy, prune with `keep`, pins, ref sync only where pins changed, refs reconciled on load, old-shape entries and unknown fields dropped); harness route tests with mini-pi and a fake `gh` (`testing/pr-repo.ts`: a bare origin with `refs/pull/<n>/head`, cloned with a GitHub URL that `insteadOf` rewrites): open (idempotent, not a PR, refusals, right after a new conversation's first message), close, refresh (nothing to the agent), the PR diff, files at a commit, poll (one `ls-remote` for the set, merged PRs skipped, after turns, shared and failing polls, a refresh during the `ls-remote`), malformed PR numbers, a prompt naming PRs sent as typed, clones, fork and tree navigation allowed, deletion pruning.
- **Extension**: `resources_discover` offers the skills directory, and `pi-code-prs` has its frontmatter.
- **Web**: the tab model (PR tabs, opening PRs, fallback, close), the PR tab (header states, Refresh, description, diff, the not-a-repo and failed-diff states with Retry, references, switching tabs), the pane and phone page strips, `#N` linking in the composer, user messages and assistant Markdown, PR links in assistant Markdown (same repo bare or with text, `/files`, another repo, no repo), the GitHub link chip after each PR chip in assistant Markdown (its URL and new-tab anchor, none without a repo, a click going to GitHub rather than the pane), opening a PR by a click (new, loading until the route answers without a `prs` frame, already open, not a PR, phone, no `/rpc` call), opening a sent message's PRs (after the send, the pane at once on the last, loading while opening, only the typed text, an extension or template command's PRs, silent failures: a non-PR skipped, a `gh` or network failure ending the opens, focus on desktop, none on phones, none after a failed send or a session change, no `/rpc` call beyond the prompt), the queue display, outline, tree and history of `<pr>` blocks, the poll on open.

## Limitations

- Only `origin` counts: PRs on other remotes (`upstream` in a fork) aren't found.
- Outdated tracks pushes only; new comments reach the tab with a Refresh, and the agent only by asking it.
- Polling happens on open/switch and after turns; nothing watches GitHub in between (no webhooks).
- Merged PRs aren't polled; a closed PR is polled like an open one.
- The agent reads a PR live with `gh` and `git`, not the tab's pins, so it may see newer commits than the tab; Outdated shows when.
- The PR's title, state and description come from `gh pr view`, the pinned head from the fetch right after it; a push in between pins the newer head with the older metadata.
- No UI to post comments or check out; the agent does both with `gh`/`git` when asked.
- Not available in the pi TUI: there `#N` is plain text.
- The pinned refs live in the user's repository under `refs/pi-code/pr/`; they go once no stored PR pins them. Servers with different data dirs share them per repository, so each deletes the refs only the other's conversations pin.
