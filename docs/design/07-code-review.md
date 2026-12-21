# Code review and line references

Review the project's git changes and files next to a conversation, and send line references from them into the composer. References are inline `@path:N` text that pi passes to the model verbatim; pi-code colours them in the `link` colour and makes them clickable wherever they appear. Decisions and rationale: [`../../maps/2026-10-09-code-review.md`](../../maps/2026-10-09-code-review.md). Where this document overlaps `01`–`06`, it takes precedence.

Terms:

- **Changes**: the git diff of the agent's project in one of two modes (below). It replaces the full-page diff of `03`.
- **Files**: a fuzzy file search over the project and a file viewer.
- **Review panel**: the Changes and Files tabs, then a tab per PR open in the conversation ([`10-pr-review.md`](10-pr-review.md), "Review pane"). On desktop it is a pane beside the conversation, which also holds the session tree (a Tree tab); on phones it is the `/agents/$agentId/diff` page.
- **Reference**: `@path:N` or `@path:N-M` text, optionally naming a commit (`@<sha>:./path:N-M`).

All paths in this feature are relative to the agent's cwd, which is what the model reads and writes. Every git command runs in the cwd, so a conversation in a subfolder of a repo sees only that subtree.

## Diff modes

| Mode | Old side | New side | Untracked files |
|---|---|---|---|
| Uncommitted (default) | `HEAD` (the empty tree without commits) | working tree | included |
| Branch, uncommitted off (the toggle's default) | `merge-base(<base>, HEAD)` | `HEAD` | not included |
| Branch, uncommitted on | `merge-base(<base>, HEAD)` | working tree | included |

- Branch mode shows what the current branch changed since it left `<base>`, PR-style. `<base>` is picked from the branch list (local and `origin`), defaulting to the detected default branch (`GET git/branches`). The diff uses `origin/<base>` when it exists, else the local branch: worktrees start from `origin/main`, and a stale local `main` would add upstream commits to the diff. `POST git/fetch` (the Fetch button) updates the `origin/*` refs on demand.
- The mode, base and toggle are per conversation, in the review state (Web client).
- Version naming depends on the mode (References): the old side is always a commit; the new side is one only in branch mode with uncommitted off.

## Server

### `GET /api/agents/:id/git/diff?base=<branch>&uncommitted=1`

`gitDiff(cwd, { base?, uncommitted? })` (`git/git.ts`):

- Every command runs in the agent's cwd. Tracked diffs use `--relative`, so paths are cwd-relative and changes outside the cwd's subtree are left out; untracked files come from `git ls-files --others --exclude-standard` run there. Blob lookups use `<rev>:./<path>`.
- Without `base`: uncommitted mode (tracked files against `HEAD`, plus untracked files as new-file patches); `uncommitted` is ignored.
- With `base`: `base` must not start with `-` or be `HEAD` (which would match the symbolic `origin/HEAD`), and `refs/remotes/origin/<base>` or else `refs/heads/<base>` must exist as written (`git show-ref --verify --quiet`, which rejects expressions such as `main~1`), else `400 invalid_body` "unknown branch <base>". The first that exists is `<ref>`. A repo without commits → `400 invalid_body` "no commits yet". `git merge-base <ref> HEAD` exiting 1 → `400 invalid_body` "<base> and HEAD have no common commit".
  - `uncommitted=1`: tracked files diffed from the merge-base to the working tree, plus untracked files.
  - Otherwise: `git diff <merge-base> HEAD`. Size checks use blob sizes (`git cat-file -s`) at `HEAD`, or at the merge-base for deleted files. Each file whose working-tree copy differs from `HEAD` (in `git diff --name-only -z --relative HEAD`) gets `worktreeChanged: true`.
- Limits: files over 1 MB (`MAX_PATCH_BYTES`) are listed `tooLarge` without a patch, binary patches are flagged, nested repos are listed without a patch.
- Outside a work tree → `404 not_a_git_repo`.

```ts
interface GitFileDiff {
  /* path, oldPath, status, patch, binary, tooLarge as before */
  worktreeChanged?: true;      // branch mode without uncommitted: the working tree differs from HEAD
}

interface GitDiffResponse {
  files: GitFileDiff[];
  oldRev?: string;             // `git rev-parse --short` of the old side (HEAD or the merge-base); absent without commits
  newRev?: string;             // short sha of HEAD when the new side is HEAD; absent when it is the working tree
}
```

### `GET /api/agents/:id/git/branches`

`listBranches(cwd)` (`git/refs.ts`):

```ts
interface GitBranchesResponse {
  branches: string[];          // local and origin branches, most recent commit first
  defaultBranch: string | null;
}
```

- `branches`: `git for-each-ref --sort=-committerdate --format=%(refname) refs/heads refs/remotes/origin`, with `refs/heads/` and `refs/remotes/origin/` stripped, `origin/HEAD` skipped, and a name on both kept once at its first position (`refname:short` would write `heads/x` when a tag is also named `x`, and blur `x` with `origin/x`).
- `defaultBranch`: the branch named by `refs/remotes/origin/HEAD` (`git symbolic-ref --quiet`, `refs/remotes/origin/` stripped) if it is in `branches`, else `main`, else `master`, else `null`. With `null`, branch mode waits for a pick.
- Outside a work tree → `404 not_a_git_repo`.

### `POST /api/agents/:id/git/fetch`

`fetchOrigin(cwd)` (`git/refs.ts`), after `requireWorkTree`: `git fetch origin` with a 60 s timeout. It never prompts: `runGit` sets `GIT_TERMINAL_PROMPT=0`, and ssh gets `-o BatchMode=yes` unless the user set `GIT_SSH_COMMAND`, `GIT_SSH` or `core.sshCommand` (shared with worktree creation and PR review, which passes refspecs: `git fetch --no-tags origin <refspec>…`).

- → `204`. No `origin` remote, a network or an auth failure → `502 git_failed` "git fetch origin failed: <git's stderr>".
- Outside a work tree → `404 not_a_git_repo`.

### `GET /api/agents/:id/files?q=<text>`

`searchFiles(cwd, q)` (`git/files.ts`):

- The candidates (`listProjectFiles`) are listed on every request, with no cache, cwd-relative:
  - Inside a work tree: `git ls-files --cached --others --exclude-standard -z` run in the cwd: tracked plus untracked files that aren't ignored, deduplicated, without nested-repo entries (ending in `/`).
  - Outside one (`gitTopLevel(cwd)` is null): `walkFiles(cwd)`, a walk of the cwd with `readdir`. It skips folders named `.git`, `node_modules`, `.venv`, `venv`, `__pycache__`, `dist`, `build`, `target`, `.next`, `.cache` and `Library` (`SKIPPED_DIRS`; macOS's `Library` is never project content, and reading its app containers from the home folder triggers macOS privacy prompts) and folders it can't read, doesn't follow symlinked folders (so it neither loops nor leaves the cwd), lists symlinks to files, and stops at 20,000 files (`MAX_WALK_FILES`): the cwd may be as large as the home folder. It goes breadth-first, so the cap keeps shallow files over deep ones, and ends early once the request is aborted (the client's search passes react-query's signal, aborted once a newer query replaces it). `.gitignore` files aren't read there.
- Scoring uses `fuzzysort` (server dependency, `^4`) with keys path and basename: `go(q, targets, { keys: [path, basename], limit: 10, threshold: 0, scoreFn: (r) => (r[1].score > 0 ? 1 + r[1].score : r[0].score) })`. Scores are 0–1 and an unmatched key scores 0, so every file whose basename matches ranks above every file matched only across directories (F16).
- `q` is trimmed. An empty `q` → `{ files: [] }`; over 200 characters → `400 invalid_body`.
- → `200 { files: string[] }`, best first, at most 10, inside a work tree or not.

### `GET /api/agents/:id/files/content?path=<path>`

`readProjectFile(cwd, path)` (`git/files.ts`) reads the working-tree copy:

- `path` is cwd-relative or absolute and is resolved against the cwd; an empty or missing `path` → `400 invalid_body`. Its realpath must be inside `realpath(cwd)`, else `400 invalid_body` "outside the project", which covers `..` and symlinks leading out. Missing, or not a regular file → `404 file_not_found`. It works outside a work tree too; only a read at a commit (`rev`, [`10-pr-review.md`](10-pr-review.md)) answers `404 not_a_git_repo` there.
- The diff's limits apply: over 1 MB → `tooLarge`, no content. A NUL byte in the first 8000 bytes (git's heuristic) → `binary`, no content. Otherwise the content is decoded as UTF-8.

```ts
interface FileContentResponse {
  path: string;                // cwd-relative, normalized
  content?: string;            // absent when binary or tooLarge
  binary: boolean;
  tooLarge: boolean;
}
```

### Routes and errors

`http/review-routes.ts` holds `/:id/git/diff`, `/:id/git/branches`, `/:id/git/fetch`, `/:id/files` and `/:id/files/content`. It is mounted at `/api/agents` beside `agentsRoutes` and resolves agents through `manager.require`. One new code: `file_not_found` (404).

### Refresh signal

`AgentPipeline.refreshGitStatus` publishes `git_status` after every scheduled refresh (2 s after `turn_end` and after a `!` command), changed or not. The startup read publishes only when the status differs. The status itself changes rarely (`dirty` ignores untracked files), so the event, not its content, is the signal: the web client refetches on every `git_status` (F13).

## References

### Syntax

```
@src/app.ts:42              one line
@src/app.ts:40-45           a range
@"my dir/a.ts":40-45        a path with whitespace, quoted (pi's TUI convention)
@3f2a9c1:./src/app.ts:40-45 lines of a committed version: git's `<rev>:./<path>`
```

- **Shape**: `@`, an optional `<rev>:`, a path, `:`, then `N` or `N-M`. Line numbers are decimal, 1-based and have no leading zero; `M > N` (`N-N` and `M < N` don't parse).
- **Rev**: 7–40 lowercase hex characters, always a commit sha (`git rev-parse --short` output), never a moving ref like `HEAD`.
- **Path**: quoted (`"…"`, no `"` or line break inside) or bare (no whitespace, `"` or backtick). The line spec is the first `:N` or `:N-M` followed by the End rule, so a bare path may contain `:` but no such segment: `@src/a.ts:12:5` (line:column) is line 12 of `src/a.ts`. A path is cwd-relative; absolute paths parse too.
- **Start**: a reference starts at the beginning of the text, after whitespace, or right after a backtick, so that inline code (`` `@a.ts:3` ``) counts in plain-text user messages.
- **End**: a reference is followed by the end of the text, whitespace, or one of `` ` . , ; : ! ? ) ] } ' " ``.
- Not references: `@scope/pkg`, `@someone`, `@a.ts` (no line), `a@b.c:25`, `(@a.ts:3)`. Bare `path:N` isn't linked (F17).

### Shared module

`packages/protocol/src/code-refs.ts` is the single implementation of the syntax. It is used by the composer overlay, whole-reference delete, insertion and transcript coloring:

```ts
interface CodeRef { path: string; start: number; end: number; rev?: string }
interface CodeRefMatch extends CodeRef { index: number; length: number }  // UTF-16 offsets in the text

/** `@path:N` / `@path:N-M` / `@rev:path:…`; null when the path can't be written (contains `"` or a line break, or is empty). */
function formatCodeRef(ref: CodeRef): string | null;
/** Every reference in `text`, in order, non-overlapping. */
function findCodeRefs(text: string): CodeRefMatch[];
```

`formatCodeRef` quotes a path whose bare form wouldn't read back as the same path: one that contains whitespace or a backtick, begins like a rev (`<7–40 hex>:`), or contains a `:N` segment that would end it early (`a:3`). It writes `N` when `start === end`. With a rev, it writes a path not starting with `./` or `../` as `./<path>`: git resolves `<rev>:./<path>` from the current directory, so `git show <sha>:./<path>` works from a subfolder cwd, while `<rev>:<path>` resolves from the repo root. `findCodeRefs` drops that `./` after a rev, so a reference's `path` is cwd-relative either way and `formatCodeRef` output round trips.

### Version naming

A reference names a version only when its lines may not match the file on disk:

| Selected in | Side | Reference |
|---|---|---|
| Changes | old (deleted or old-side lines) | `@<oldRev>:./<oldPath ?? path>:N-M` |
| Changes, new side is HEAD | new | `@<newRev>:./<path>:N-M` when the file has `worktreeChanged`, else `@<path>:N-M` |
| Changes, new side is the working tree | new | `@<path>:N-M` |
| A PR tab ([`10-pr-review.md`](10-pr-review.md)) | new | `@<newRev>:./<path>:N-M` (the PR head isn't on disk) |
| File viewer | — | `@<path>:N-M`; `@<rev>:./<path>:N-M` for a file opened at a version |
| Transcript edit/write diff | either | `@<path>:N-M`, as shown, never versioned (F14) |

A transcript tool diff's path is the tool's `path` argument, made cwd-relative when it is an absolute path inside the cwd. A path `formatCodeRef` can't write isn't inserted; a toast says so.

## Composer

### Draft store

`store/drafts.ts` holds one draft per conversation. It keeps the text across navigation (F9) and is the composer's only text state. Each non-empty draft's `text` and `selection` are persisted to `localStorage` (`pi-code:drafts`), so they survive a reload; `attachments` (possibly large images), `external` and `historyIndex` last for the tab's lifetime and read as `EMPTY_DRAFT`'s after a reload. A storage error (quota, unavailable storage) leaves drafts in memory only, until a later write succeeds. Each stream baseline drops the drafts of agents it doesn't list (closed conversations), except those whose snapshot is still loading (`05-desktop.md`, "Frames"); agent ids survive server restarts, so drafts do too:

```ts
interface Draft {
  text: string;
  selection: { start: number; end: number };  // the textarea's, updated on select/input/blur
  attachments: Attachment[];                  // features/conversation/attachments.ts
  external: number;                           // bumped by changes made outside the composer
  historyIndex?: number;                      // while browsing prompt history, the entry shown, 0 the newest
}

interface Drafts {
  drafts: Record<AgentId, Draft>;
  edit(agentId, text, selection): void;       // typing
  setAttachments(agentId, attachments): void;
  replace(agentId, text): void;               // fork, share, set_editor_text, Stop & edit; caret at the end; bumps `external`; ends browsing
  recall(agentId, text, selection, historyIndex): void; // prompt history; bumps `external`
  insertReference(agentId, ref: string): void; // at the selection; bumps `external`
  clear(agentId): void;                       // on send; ends browsing
  prune(keep: (agentId) => boolean): void;    // the live registry, on each baseline
}
```

- Sending clears the draft before the request. A failed send restores the text and attachments only into a still-empty draft, so text typed while the request was in flight survives and a second Enter has nothing to send.

- `insertReference` replaces the selection with the reference. It adds a space before it unless it lands at the start or after whitespace, and a space after it unless whitespace follows. The caret goes after the inserted text.
- When `external` changes, the mounted composer focuses the textarea and applies the stored selection. A composer mounting later (phone, back from the diff page) does the same if `external` changed since its last mount.
- Prompt history (`docs/design/09-ui-overhaul.md`, "Composer") keeps its position in `historyIndex`, so leaving the conversation mid-browse doesn't lose it. Typing and `insertReference` keep `historyIndex`; attachments are untouched.
- Fork (`session-actions.ts`) and share (`share-screen.tsx`) hand text over with `replace`; `useConversationUi` holds only the action-sheet state.

### Highlight overlay

`ComposerInput` (`features/conversation/composer-input.tsx`) is the native `<textarea>` over an `aria-hidden` mirror `div` (F7, F8):

- Both have the same font and size (`text-prose`), padding, line height, `whitespace-pre-wrap break-words` wrapping and width. Both have `scrollbar-gutter: stable`, so the textarea's scrollbar past `max-h-[220px]` doesn't narrow its text against the mirror's. The mirror renders the text with every `findCodeRefs` match in a `text-link` span (`REF_COLOR`), plus a trailing zero-width space so a final empty line keeps its height.
- The textarea has `text-transparent`, a visible caret and a translucent selection color. The mirror sits behind it, `pointer-events-none`, and copies its `scrollTop` on `scroll`. Autosizing (`field-sizing-content`, or the existing fallback) stays on the textarea; the mirror fills the same box.
- IME, autocorrect and the caret stay native. Typing inside a reference edits it as plain text, so a broken reference turns back to normal color.

### Whole-reference delete

In `onChange`, the new value is compared with the previous one. When the edit only removes text, and the removed range overlaps a reference of the previous text without covering it, the whole reference is removed instead and the caret goes to where it started. This covers Backspace, Delete, cut and keyboards that recompose the previous word, whatever events they send. Insertions are left alone.

- The removed range comes from the selection before the edit: the selection itself when it was a range, else the characters just before (Backspace) or after (Delete) the caret, whichever yields the new value. The common prefix and suffix are the fallback. Prefix and suffix alone misplace a deletion among repeated characters: deleting a selected `@ ` from `x @ @a.ts:3` looks like deleting ` @`, which overlaps the reference.
- While an IME composes (`nativeEvent.isComposing`), the value isn't rewritten: rewriting it mid-composition makes Gboard abort or duplicate the composition. On `compositionend` the value is compared with the one at `compositionstart` and the same rule applies.

## Line selection

### Diff viewer

`DiffViewer` (`components/diff`) gains:

```ts
interface LineSelection { side: "old" | "new"; start: number; end: number }

interface DiffViewerProps {
  /* patch, fileName, className, maxLines as before */
  onSelectLines?: (selection: LineSelection) => void;
  selection?: LineSelection | null;            // lines to mark; null clears; undefined leaves the library's own mark
  scrollTo?: { line: number; nonce: number };  // new-side line to center
  content?: string;                            // the full text of both sides (file viewer)
  flush?: boolean;                             // no border or rounding of its own (Changes tab)
}
```

With `onSelectLines`, `diff-view-impl.tsx` renders `DiffViewWithMultiSelect` (F3) and reports `onMultiSelectComplete`'s range. Without it, it renders `DiffView`. Without `selection`, a finished selection stays marked through the library's preselected lines until the next one.

- **One `DiffFile` per patch.** The view's `data` is memoized on the parsed patch, and `DiffViewWithMultiSelect` is keyed on it. The library builds a new `DiffFile` whenever `data` is a new object and clears the old one, while its selection manager keeps the `DiffFile` it was created with; an inline `data` would leave the manager with a cleared file after any re-render (new props, theme, a refetch), so selections would report no lines and mark nothing. A new patch remounts the view with a new manager.
- **`selection`** is applied through the view's ref: `clearSelection` (dropping the library's own just-finished selection), then `setPreselectedLines` with the range, or `{ old: [], new: [] }` for `null`. It is applied in an effect, after the library's own mouseup handling: the library clears the preselection on mousedown and marks only the line just tapped after calling `onMultiSelectComplete`, so a range set from inside that callback would be overwritten.
- **Font size**: the persisted `diffFontSize` preference (`store/ui-prefs.ts`, 11, 12, 13, 14 or 16px, default 13) goes to the library's `diffViewFontSize`, which sizes the code and the line-number column, and to the plain-text fallback. Settings has a "Diff text size" section; the review panel header steps it with smaller/larger buttons.
- **When it applies**: `selection` and `scrollTo` are applied on the view's mount and on each change (of value, or of `nonce`), once the rows exist. The view is lazy-loaded and builds its rows in its own effects, and behind the large-patch guard it mounts only after "Show anyway"; so the impl waits for the new-side line-number cells (`[data-line-new-num]`; for `scrollTo`, that line's cell) with `requestAnimationFrame`, giving up after 60 frames. `scrollTo` scrolls that row into view, centered.

### Selectable diff

`SelectableDiff` (`features/review/selectable-diff.tsx`) wraps `DiffViewer` for every selectable surface: Changes, the file viewer and transcript edit/write diffs. It takes `toReference(selection) → CodeRef`, an optional `onAdded` and an optional `highlight` (`{ start, end, nonce }`, new side). It turns a selection into `formatCodeRef(toReference(selection))`, inserts it with `insertReference` and runs `onAdded`. The agent id comes from the conversation store (`useConversation`), as does the cwd transcript renderers relativize their paths against, since tool renderers get neither. As `selection` it passes `highlight` on desktop; on phone, the pending selection while it owns one, else `highlight` or `null`, so a diff that loses the pending selection unmarks it. `highlight` also goes as `scrollTo`.

- **Desktop** (≥1024px): a click on a line number selects one line, a drag across line numbers selects a range on one side (no shift-click). Releasing the mouse inserts the reference and focuses the composer. Hovering a line shows a small `link`-coloured button with a message-plus icon on the right edge of its line-number cell, level with the line's first row. It is CSS-drawn on the cell itself (`components/diff/diff-theme.css`), so a click or drag on it is the same action as on the line number; it has no tooltip. It shows on fine pointers that hover only, never on a selected line or during a drag.
- **Phone** (<1024px): taps on the line-number column reach the library as the browser's compatibility mouse events, each completing a one-line selection. A bar fixed at the bottom of the screen (`AddToChatBar`, rendered by the `SelectableDiff` that owns the pending selection) follows the selection. The first tap marks the start line and the bar reads "Tap the last line" with **Cancel**. The second tap on the same side marks the range from the first to the second line (either order); tapping the same line twice gives one line. The bar then shows the reference text, **Add to chat** and **Cancel**. A tap on the other side, or a third tap, starts over. A completion spanning several lines (a mouse drag in a narrow desktop window) becomes the range directly. A new patch for the diff (an auto-refresh can shift its lines) clears its pending selection. One pending selection exists at a time across the screen (`features/review/line-selection.ts`, a small Zustand store keyed by the diff instance); other diffs clear theirs. **Add to chat** inserts the reference, clears the selection and runs `onAdded`. The review page passes navigation back to `/agents/$agentId`, so each trip adds one reference; in the transcript the selection just clears.
- Diffs are always unified, so a context line selects the new side and a deleted line the old side, as the library decides.

Transcript renderers (`tools/file-edits.tsx`) render `SelectableDiff` with the tool's path, made relative to `agent.cwd` from the conversation store.

## Review panel

`ReviewPanel` (`features/review/review-panel.tsx`) renders the tab bar, diff text size buttons (not on Tree) and a Refresh button for the active tab (Changes, Files and PR tabs; the Tree follows the live store), and the active tab. It is used by the desktop pane, which offers Changes, Files and Tree (`paneTabs`), and the phone page, which offers Changes and Files (`pageTabs`, its `tabs` prop); both add a tab per open PR after them, in one list ([`10-pr-review.md`](10-pr-review.md), "Tabs"). The tab shown is `tabOf(review, tabs)`: the stored tab, or Changes when the host doesn't offer it (Tree on the phone page, or a PR no longer open). Each host lays out the header around the tabs and their controls (`header`), adds its own controls after Refresh (`trailing`) and shows the tabs as a segmented control (`classNames`, `SEGMENTED_TABS`): the pane in its 60px `PanelHeader`, the phone page beside the text size and Refresh under its phone header. Below its header, the active tab fills the panel's own scroll area at full width: the Changes tab is flush with the edges, the Files tab has a small inset (`px-2 pt-3`).

### Review state

`features/review/review-state.ts`: a Zustand store keyed by agent id. Only `paneOpen` and `tab` are persisted, to `localStorage` (`pi-code:review`), and only for conversations with the pane open; the rest lasts for the tab's lifetime. A stored entry without a tab, or with one this build doesn't know, reads as Changes:

```ts
interface ReviewState {
  paneOpen: boolean;                                   // desktop only
  tab: "changes" | "files" | "tree" | `pr:${number}`;  // "tree": desktop pane only; `pr:N`: an open PR's tab (10-pr-review.md)
  diff: { mode: "uncommitted" | "branch"; base?: string; uncommitted: boolean };
  files: { query: string; path?: string; rev?: string; target?: { start: number; end: number; nonce: number } };
  tree: { collapsed: string[] };                       // session tree's collapsed branch points
}
```

`useReview(agentId)` reads an entry with defaults (`paneOpen: false`, Changes, uncommitted mode). Setters update the entry, among them `openPane(agentId, tab?)`, `setTab`, `leaveTab(agentId, tab)` (back to Changes when the conversation shows `tab`, a closed PR's), `togglePane`, `toggleTab(agentId, tab, tabs)` (opens the pane on `tab`, or closes it when it already shows `tab`, as `tabOf` reads it for the host's `tabs`) and `openFile(agentId, path, target?, rev?)`, which switches to the Files tab and gives `target` a fresh `nonce`, so opening the same lines again scrolls to them again.

### Changes tab

`ChangesView` (`features/review/changes-view.tsx`) is flush with the pane: a toolbar, a compact file list, then every file's patch under a sticky header.

```
[Uncommitted|Branch]  [⑂ main ⇅]  (○) Include uncommitted  ⟳ Fetch      5 files +17 −2
                      └─────────── branch mode only ───────────┘
M  src/features/review/changes-view.tsx                                          +9 −1
A  src/components/ui/switch.tsx                                                  +4 −0
R  docs/old.md → docs/new.md
────────────────────────────────────────────────────────────────────────────────────
▾ M  src/features/review/changes-view.tsx                                         +9 −1   ← sticky
  @@ -10,14 +10,15 @@ …                                                            ← flush diff
```

- **Toolbar**: one wrapping row under the panel header. The mode is a segmented control (radix `ToggleGroup`, `type="single"`: items are `radio`s, and the active one stays on when clicked again). In branch mode the base picker, the Include uncommitted switch (`Switch`) and a ghost Fetch button follow on the same row. The totals ("5 files" muted, `+n` in `diff-add`, `−m` in `diff-del`, mono and tabular) sit at its right end once a diff with files has loaded. Items wrap to a second row only when the pane is too narrow for them.
- **Base picker** (`BranchPicker`, `features/review/branch-picker.tsx`): an outline button with `role="combobox"` (name "Base branch") that shows the base and opens a popover with a cmdk search over `GET git/branches` (`["agent", id, "branches"]`, fetched when branch mode is shown), the current base checked. A stored base missing from the list is listed first. It defaults to `defaultBranch` until a base is stored; with no default and no stored base, the button reads "Pick a branch" and the body asks to pick one. Errors from the diff (an unknown or deleted base) show inline with the picker still usable.
- Fetch runs `POST git/fetch` only when pressed (`fetchOrigin`, a mutation). It is disabled with a spinner while running; a failure shows "Couldn't fetch: <message>" under the toolbar; success invalidates the agent's diffs and branches.
- Query `queryKeys.gitDiff(agentId, mode, base, uncommitted)` = `["agent", id, "review", "diff", …]` → `getGitDiff(id, { base, uncommitted })`.
- **File list** (`nav` "Changed files", shown with two or more files): one line per file with its status badge, path and counts. A click expands the file and scrolls its section to the top of the pane (`scrollIntoView({ block: "start" })`).
- **File sections** (`FileCard`, `features/review/file-card.tsx`, also a PR tab's): each file's header sticks to the top of the panel's scroll area (`sticky top-0`, or below a PR tab's sticky header; opaque: `bg-background`, the page both hosts' panels sit on) while its patch scrolls under it, with no rule below the header; in Changes one hairline under each section separates the files. The header is a collapse toggle (`aria-expanded`, chevron) with the status badge, the path and `+n −m` (or "binary" / "too large"). Collapsing a file whose header is stuck scrolls back to the header first. The patch is `SelectableDiff` with `flush`, sitting directly under the header without a border of its own; binary, too-large (1 MB) and patch-less files show a one-line message instead.
- **Status badge**: a 16px tinted square with the letter, its name as `title` and screen-reader text: A and U `diff-add`, D `diff-del`, M and R muted (`muted` square, `muted-foreground` letter): amber is kept for "needs input".
- **Paths**: the directory muted and the basename in the foreground, in mono; the directory truncates before the basename. A rename shows `old → new`; the full text is the element's `title`.
- **Expanded by default**: every file starts expanded, unless the diff has more than `EXPAND_MAX_FILES` (30) files or more than `EXPAND_MAX_LINES` (3000) added plus deleted lines, where every expanded file would mount a diff view at once; then they all start collapsed. Per-file expansion is kept across refetches of the same mode and reset when the mode, base or toggle changes. `DiffViewer`'s own guard ("Show anyway" past 1500 lines) still applies inside each file.
- **Empty states**: a centered icon in a muted circle, a message and, where useful, an action. Uncommitted mode with a clean tree: `CircleCheck`, "No changes", "The working tree is clean." and an outline button "Compare with <base>", naming the stored base or else the default branch (the empty state fetches the branches for it), or "Compare with branch" while neither is known; it switches to branch mode. Branch mode: `GitCompare` and "No changes against <base>". No base: `GitBranch` and "Pick a base branch to compare with."
- Each file's `SelectableDiff` gets `toReference` per Version naming from the response's `oldRev`, `newRev` and the file's `worktreeChanged`.

### Files tab

`FilesView` (`features/review/files-view.tsx`) shows the search, or the viewer once a file is open:

- **Search**: the cmdk `Command` with `shouldFilter={false}`. The input is debounced 250 ms (`useDebouncedValue`), as the project picker's path field, and queries `GET files?q=` (`["agent", id, "files", q]`). It shows up to 10 results, the basename in front and the directory muted, picked with the arrow keys and Enter or a tap. An empty query shows "Type to search files". The query is kept in the review state.
- **Viewer** (`features/review/file-viewer.tsx`): a header with the path and a back button to the search, sticking to the top of the panel's scroll area (`sticky top-0`, opaque `bg-background`) while the file scrolls under it, then `GET files/content` (`["agent", id, "review", "file", path]`). Text renders through `SelectableDiff` with a synthetic all-context patch, `fileAsPatch(path, content)` (`parse-patch.ts`): `--- path` / `+++ path` / `@@ -1,N +1,N @@` and every line prefixed with a space. The content also goes to `DiffViewer` as `content`, the library's file text for both sides: from a patch without changes alone, the library composes no lines. The old-number column is hidden by the viewer's wrapper class, `diff-single-number` (rules in `diff-theme.css`, unlayered like the library's stylesheet so they win over it). `DiffViewer`'s existing guard ("Show anyway" past 1500 lines or 400k characters) applies. `binary`, `tooLarge` (1 MB), an empty file, `file_not_found` ("This file no longer exists") and, for a file at a commit, `not_a_git_repo` get messages. A `target` passes as `highlight` (marked and scrolled to once the rows render, after "Show anyway" included); a target past the file's last line opens the file without a highlight and a toast "<path> has only N lines".
- References from the viewer are `@path:N-M` (always the new side).

### Outside a git repository

Files works as inside a work tree, over the walked files (`walkFiles`); Changes is disabled. The client reads "not a repository" from the conversation store's `gitStatus`: `null` once read outside a work tree, absent until the agent first reads it (and while its reads fail). Only `null` disables Changes; an absent status (a placeholder before the snapshot, awaiting trust, starting, a failed read) counts as a repository, so the tab isn't disabled only to be enabled again. The read status outlives the agent's exit and restarts, so the tab doesn't flip meanwhile.

- The Changes tab stays in the strip with `aria-disabled` and the title "Not a git repository" (not `disabled`, which would hide the title); a click or Enter on it does nothing.
- `tabOf(review, tabs, inRepo)` shows Files in place of Changes, so a stored or default Changes tab reads as Files without changing the stored tab. The pane and the phone page share this through `ReviewPanel`. Tree and PR tabs are unaffected (no PR can be open outside a repository).
- A Changes view reached before the status is known still shows "This project isn't a git repository." on `not_a_git_repo`, as do PR tabs and a file opened at a commit.

### Auto-refresh

When `LiveRegistry` applies a `git_status` event to an opened store, or hydrates a store after a snapshot refetch (events arriving during the refetch are dropped), it invalidates `["agent", id, "review"]`. That refetches the mounted Changes diff and open file, and marks the others stale. Branches and search results aren't refetched. The Refresh button refetches the active tab's queries (on a PR tab, re-pins the PR).

## Desktop pane

At ≥1024px (`useIsDesktop`), the conversation route renders, when `paneOpen`, the review panel as a pane beside the main panel (mockup [`mockups/redesign.html`](mockups/redesign.html), screen E):

```
┌ sidebar ┬ main panel                          ┬ review pane                          ┐
│         │ title · status · place  (Review)(⋮) │ (Changes|Files|Tree|#12)  A↓ A↑ ⟳ ×  │
│         │ transcript · composer               │ toolbar / search · diffs, viewer     │
│         │                                     │ / session tree                       │
└─────────┴─────────────────────────────────────┴──────────────────────────────────────┘
```

- `ConversationScreen` becomes a row of two panels (`DesktopPanel`): the main panel and `ReviewPane` (`features/review/review-pane.tsx`), each with its own scroll. The main panel keeps the equal split it gets beside the docked sidebar, half of the room right of it less the panels' gaps, whatever the sidebar's state; the pane, `--pane-width` wide, takes the rest, so it matches the main panel beside the docked sidebar and is 228px wider beside the strip ([`05-desktop.md`](05-desktop.md), "Layout"). Neither is capped, and the pane never collapses the sidebar. The pane can't be resized. The transcript and composer column keeps its `max-w-[46rem]` cap and fits the panel ([`09-ui-overhaul.md`](09-ui-overhaul.md), "Layout"). The conversation outline in the transcript's right margin needs 78rem of transcript width, so the pane hides it ([`09-ui-overhaul.md`](09-ui-overhaul.md), "Conversation outline"). Scoped dialog sheets stay in the main panel; the pane stays usable while one is open.
- **Review toggle**: the conversation header's chip, "Review" with the changed files' count while the pane is open (the toggle follows the Changes tab's diff then, refetched on every `git_status`; closed, a cached diff may be stale, so it shows a muted dot while `gitStatus.dirty` instead), `aria-pressed` and `brand-soft` while the pane is open, `aria-controls="review-pane"`. It calls `togglePane`: the pane opens on its stored tab (`tabOf`), and closes. The ⋮ menu's Review changes and Session tree open the pane on Changes and on Tree.
- The pane header (60px, level with the conversation header) holds the tabs as a segmented control (Changes, Files, Tree, then one per open PR), the diff text size buttons and Refresh (not on Tree) and a Close (×, "Close pane") button, which moves focus to the Review toggle.
- **Tree tab**: the tree view the phone's tree page shows (`TreeView`, [`03-web-client.md`](03-web-client.md), "Tree screen"), without a header of its own. Go here and Fork from here end on `/agents/$agentId`, where the pane already is, so it stays open on Tree.
- Other ways in: `/diff` toggles the pane on Changes (`toggleTab`); `/tree` opens it on Tree; a `#N` reference, or a sent message naming PRs, opens it on a PR's tab; the changed-files card's rows and Review changes open it on Changes (`openPane`, never closing it) and line references open Files.
- `paneOpen` and the tab are per conversation and survive a reload (review state).
- `/agents/$agentId/diff` on desktop opens the pane on the tab it shows, or Changes instead of Tree, and `/agents/$agentId/tree` opens it on Tree; both replace themselves with `/agents/$agentId`.
- Under Window Controls Overlay the main panel's header takes `--titlebar-right` from the pane's width and the gaps while it is open, and the pane's header sits at the window's right edge, padding clear of the browser's controls.
- Below 1024px the pane isn't rendered and the phone flow applies, whatever `paneOpen` says.

## Phone page

`/agents/$agentId/diff` (`features/diff/diff-screen.tsx`) is the review panel as a page, under the phone header ([`03-web-client.md`](03-web-client.md), "Phone shell"): back to the conversation, "Changes" over the Changes tab's `+n −m` (a zero side left out), and ⋮ for the session sheet. Below it a segmented control holds the Changes and Files tabs, then a tab per open PR, with the diff text size buttons and Refresh beside it; the active tab sits on a panel with rounded top corners (the page's `header` and `classNames` for `ReviewPanel`). The session tree keeps its own page (`/agents/$agentId/tree`). The page is `h-dvh`, so the header stays put and the tab scrolls in the panel's scroll area, where the Changes file headers stick. Files is reached only through this page's tab. The session sheet's Review changes and `/diff` navigate here. Selections use the Add to chat bar, which goes back to the conversation as the back button does, where the composer shows the draft with the reference at the saved caret.

## Clickable references

### Rendering

- **User messages** (`transcript/user-message.tsx`, committed and pending): the body after `<file>` blocks renders through `RefText` (`features/review/ref-text.tsx`). It splits plain text by `findCodeRefs` and renders each match as a `text-link` `button` showing the original text.
- **Assistant text blocks** (`assistant-message.tsx`): `Markdown` gains `refs?: boolean`. When set, the rehype plugin `rehypeRefs` (`lib/refs-rehype.ts`), appended after `harden`, splits text nodes, those inside inline `code` included, into `span[data-code-ref]` elements, mono `text-link` chips on `bg-link/12`, with `role="button"` and `tabIndex=0`. Text inside `pre` and `a` is left alone (a link to one of the folder's PRs becomes a PR reference, [`10-pr-review.md`](10-pr-review.md)), and so is every other Markdown surface (thinking, tool output, custom messages). Each text node is scanned on its own, so a node start counts as a reference start (inline code, emphasis). A click or Enter on `[data-code-ref]` is handled by delegation on the text block's wrapper, which parses the element's text again with `findCodeRefs`.

### Opening

`useOpenReference()` (`features/review/open-reference.ts`):

1. `openFile(agentId, ref.path, { start, end }, ref.rev)`, which switches to the Files tab.
2. Desktop: `paneOpen = true`. Phone: navigate to `/agents/$agentId/diff`.
3. A reference with `rev` opens the file as committed in that version (`GET files/content?path&rev`, [`10-pr-review.md`](10-pr-review.md), "Version-named references"), with an `@<rev>` chip beside the path.

The server resolves the path against the cwd, so absolute paths inside it work. Paths outside the project, missing files and, for a reference with `rev`, non-git projects show the viewer's message.

## pi extension: reference guideline

`packages/pi-extension/src/index.ts` adds the guideline to every run's system prompt through structured prompt options, leaving the user's `APPEND_SYSTEM.md` untouched (F19–F21):

```ts
export const REFERENCE_GUIDELINE =
  'When you point to specific lines of code, write the reference as `@path:N` for one line or `@path:N-M` for a range, with the path relative to the working directory. Quote paths that contain spaces: `@"dir name/file.ts":N`. The user can click these references to open those lines.';

pi.on("before_agent_start", (event) => {
  const options = event.systemPromptOptions;
  if (options.customPrompt) {
    if (!options.appendSystemPrompt.includes(REFERENCE_GUIDELINE))
      options.appendSystemPrompt = [options.appendSystemPrompt, REFERENCE_GUIDELINE].filter(Boolean).join("\n\n");
  } else if (!options.promptGuidelines.includes(REFERENCE_GUIDELINE)) {
    options.promptGuidelines.push(REFERENCE_GUIDELINE);
  }
});
```

The handler returns nothing, so pi keeps building the prompt from its sections. pi renders `promptGuidelines` only without a custom prompt (a user's `SYSTEM.md`), so with one the guideline joins `appendSystemPrompt`, which already holds the loaded `APPEND_SYSTEM.md`. The extension's `@earendil-works/pi-coding-agent` dev dependency moves from `0.87.1` to `1.1.0`, whose `BeforeAgentStartEvent.systemPromptOptions: NormalizedBuildSystemPromptOptions` has `promptGuidelines: string[]`. The protocol package keeps its own pin.

## Tests

- **Protocol**: table tests for `findCodeRefs` and `formatCodeRef` (every syntax rule, the non-references, round trips).
- **Server**: real `git` in temp dirs for the diff modes, merge-base, `worktreeChanged`, revs, subfolder scoping, branches and default detection, file listing, search ranking and reads. Harness route tests for the five routes and the `git_status` refresh. A unit test for the extension's handler.
- **Web**: unit tests for the draft store and the rehype plugin; component tests for the composer overlay and delete, `SelectableDiff` on desktop and phone (mouse events on line-number spans, with the canvas stub), the Changes tab (mode, base and switch controls, default expansion and its limits, the file list, the empty-state action), the review panel, the Review toggle, pane (its Tree tab and the tree route's redirect included) and page, the review state's persistence and its fallback for unknown tabs, the file viewer and reference opening.

Coverage per task is in [`../plan/07-code-review.md`](../plan/07-code-review.md).

## Limitations

- References from transcript edit/write diffs are inserted as shown; later edits can shift their lines, and no commit names that version (F14).
- The pane can't be resized.
- Nothing watches the working tree. Edits from an editor or a TUI pi show after the next agent turn, `!` command or Refresh (F12).
- In agent replies, only `@path:N` is linked; bare `src/foo.ts:42` isn't (F17). References in fenced code blocks aren't linked. Each Markdown text node is scanned on its own, so a reference split by Markdown syntax outside inline code (`@pkg/__init__.py:3`, whose `__init__` becomes bold) isn't linked.
- A conversation in a subfolder of a repo sees only that subtree's changes and files, while the header's dirty marker covers the whole repo.
- Branch mode compares with `origin/<base>` as of the last fetch; nothing fetches automatically. Without `origin/<base>` it compares with the local branch, which may lag behind upstream.
- Editing a reference's characters turns it into plain text; only deletions remove it whole (F8).
- Phone selection relies on the browser's compatibility mouse events for taps on the line-number column; selection is on one side only (F3).
- The flow follows the viewport width, not the input: a tablet at ≥1024px gets the desktop flow, where touch can't drag, so it selects single lines only.
- Paths containing `"` or a line break can't be referenced.
- Drafts' text and caret survive navigation, reloads and server restarts; attachments survive navigation only.
- File search lists tracked files deleted from the working tree and submodule paths; opening one says it no longer exists. The explorer is search-only, with no folder tree.
- Outside a git repository, file search reads no `.gitignore`, skips only the fixed `SKIPPED_DIRS`, and searches at most the first 20,000 files the walk finds.
