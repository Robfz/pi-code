# Plan — native desktop client

`packages/desktop`: a gpui (Rust) client for macOS with everything the web client does on desktop. The web client stays, for the phone and the browser.

Why native: streaming the same conversation takes 16% of a core against 40–47% for the web client in its own Edge, and 94–102 MB settled against 89–112 MB for the page alone. Idle it takes no CPU and 64–81 MB.

Out of scope: phone screens, share target, service worker, web push. Notifications come from `agent` frames, so they only arrive while the app runs.

## Architecture

- `protocol.rs`, `live.rs`, `session.rs`: port of `packages/protocol`. The server and every client must reduce events identically; `tests/oracle.rs` runs the TypeScript reducers and compares every step. A change to `live.ts` or `caches.ts` needs the same change here.
- `api.rs`: one method per route (`web/src/lib/api.ts`). Each request runs on its own thread and returns a future to await in `cx.spawn`. Non-GET requests need `Origin` (the server's own URL) and `Content-Type: application/json`, even without a body.
- `client.rs`: snapshots and the SSE stream, on threads, decoded there, one channel to the UI. An event that can't be read counts as missed: the snapshot is fetched again. A snapshot that can't be read shows its error, with a retry.
- `json.rs`: every decode of the server's JSON goes through it: pi's cut texts can hold half a surrogate pair, which serde refuses.
- `log.rs`: failures, on stderr and in `~/Library/Logs/Pi Code/desktop.log`, which starts over at 1 MB and keeps one before it. `Api::call` logs every request that fails, as route and kind (`ApiError::kind`), without the query. Nothing written, sent or read goes in: errors of serde and messages of panics can quote it, so only their kind and place do. Panics have a backtrace, for which the binary keeps its symbols (9 MB).
- `turns.rs` and `turns/`: the transcript as turns of steps, without UI: exploration groups, the fold of a finished turn, its stats, the status of a call, what is in flight and what the agent is doing. A port of the web's `store/{turns,tool-status}.ts` and `transcript/{grouping,live-steps,entry-view}.ts`, compared by the oracle too. `Turns::sync` brings them up to the session and says from which turn they changed.
- `tool_result.rs`: a result's texts (shared, not copied; each has an `id`, which stands for it in a row's `version`), images (the bytes of the file) and `details`, of which only the fields a renderer reads are kept: `fields` lists them by tool, `custom_fields` by type of extension message. `subagents.rs` reads those of `spawn`: of an agent's conversation, its calls, how they went and its last text.
- `rows.rs`: turns → list rows, a flat projection: a row per step or group of steps, or per part of a body that has them, and for a finished turn "Worked", its final text, the files and the footer. What is folded or closed has no rows. A block keeps its key from streaming to committed, so its view and height survive the commit; a row's `version` changes whenever its height may. Of a `!` command that isn't committed, the last 64 to 128 KB are shown; pi keeps as little of its output.
- `store.rs`: the `Store` entity: agents, sessions, branches, connection, open conversation, and acks. Views hold it and send commands through `store.api`. A message that ended is taken in along with its entry, which the server sends right after it: between the two, nothing shows it. It notifies when the open conversation changed, which is with every streamed word, and emits `OverviewChanged` for the rest: a view listens to what it shows.
- Recent conversations: the store keeps the last 7 left, whole and paused, without following their events. Opened again, one is shown as it was and the stream replays what it missed from its `seq`, or sends `resync` and a snapshot replaces it. Until then it is `behind`: it takes no message or answer, as what it shows may be over. One takes about as much memory as the JSON of its snapshot: seven of 500 entries, each with 11 MB of tool results and images, take 80 MB.
- `drafts.rs`: the `Drafts` entity (`store.drafts`): composer text, selection and attachments per conversation. Whatever else puts text in the composer goes through it (`replace`). Apart from the store, so typing re-renders nothing else. A message being sent stays in its file until the server has it; one that fails goes back ahead of the draft.
- `data_dir.rs`: the files the app keeps, one per server and purpose, written whole and renamed into place.
- `place.rs`: the window's bounds, on which display and whether it fills it, and the open conversation, recorded as they change. `app::open` opens the window there. The conversation waits in the store (`restoring`) for the first baseline, which says whether its agent is still there; it is acked only in an active window. For its first three seconds on screen the file says that it is being opened (`opening`): an app that ended meanwhile starts without it.
- `refs.rs`: references to lines and pull requests in text, a port of the protocol's `code-refs.ts` and `pr-refs.ts`.
- `user_message.rs`, `slash.rs`, `attachments.rs`: what a prompt is made of. `views/composer/`: the composer, its completions and the client's own slash commands.
- `conversation.rs`: the open conversation's session, turns, rows and list. The rows are made anew from the first turn that changed, and the list is told exactly which differ; never reset it on an event. When the row at the top of the viewport goes, as when a turn folds, the next one that stays is pinned: the transcript lays out what is above it before it draws. It also holds what the reader opened (`opened`), what rows in sight made to draw themselves (`kept`), the parts of finished calls (`KeptParts`), and the views of the texts that stream and of the long ones near the viewport: `TextView` parses over 4 KB in the background, so these are parsed ahead, and the list doesn't record a row's height before (`is_measurable`).
- The end of the transcript: the list follows it until the reader scrolls up, and again once they scroll down to within 80px of it, as `use-stick-to-bottom.ts` does (`Conversation::is_at_end`). In between, `views/jump_to_end.rs` shows the button that leads back, and whether something arrived since (`has_news`). It lies over the transcript, beside it in the tree: a child that changed would render the cached view around it.
- Selecting text: the kit's window-wide selection joins `TextView`s and the plain texts (user messages, `Lines`, and `selectable` in `views/blocks.rs`) in paint order, and ⌘C copies it wherever the focus is, unless a text field has a selection of its own. It ends when the row it started or ended in is scrolled out of sight, as the list drops that row.
- `session_actions.rs`: what the session menu, its dialogs, the model picker and the slash commands do to a session, with errors as notifications.
- `views/`: `sidebar`, `header`, `transcript`, `dock`, each an entity. `app.rs` only composes them. Every frame renders all but the cached ones, which are those with a fixed size: the first three. `views/mod.rs` has what they share: the column, the raised card, status colours as text, errors.
- `views/transcript.rs`: the list, what is parsed ahead, and `RowContext`, which every row is drawn with. `views/transcript/`: a module per kind of row. Shared with the tools: `views/look.rs` (sizes and colour roles, the only place that reads the theme for the transcript), `step_line.rs` (the one-line row and the working dots), `tool_line.rs` (a call's step line, also for calls nested in a body), `blocks.rs` (the card of a body, selectable text), `markdown.rs` and `images.rs`.
- `views/markdown.rs`: Markdown in the web's typography, on the kit's `TextView`. `MarkdownView` is a text's parsed state; the conversation holds those of streaming and long texts. The extensions of `TextView` see single nodes, so `markdown/source.rs` rewrites the text before: line breaks become hard ones, and references code spans, which `markdown/inline.rs` draws as chips. Code and HTML it has to leave as they are, so `markdown/blocks.rs` tells them from text line by line, exactly as the kit's parser does: the tests compare the two on random texts, more of them with `ROUNDS=1000000`. A text that grows has to give Markdown that grows, or `TextView` parses it whole at every word: a word that may become a reference is held back until it is complete. Code is coloured in the background once its fence closes (`markdown/code.rs`).
- Depth: the parser and the kit call themselves for what is within something else, on workers with 512 KB of stack, and a text can be anyone's. `source.rs` escapes the marks of more than 20 quotes and lists in each other and of more than 400 openings of emphasis in a paragraph; `markdown/nesting.rs` shows as it is written what still has more than 48 levels. Its test measures the stack of everything that can be in itself, at 10,000 levels: half of it at most.
- Images named in Markdown are fetched only on a click and only over HTTPS (`views/images.rs`), with macOS's own client (`macos::download`), which counts bytes as they come and refuses to be led elsewhere. The last 64 MB are held. Images are decoded one at a time, none of more than 64 megapixels. `TextView` would fetch the ones that `inline.rs` doesn't take, so its `image_source` always fails.
- A long message shows its first 8 KB; opened, the rest follows in rows of its own (`RowKind::MoreOfUser`), so only what is in sight is laid out.
- `tools.rs`: a `ToolRenderer` per tool, named in `renderer`; without one, `tools/generic.rs`. `label` says what the line shows, `body` draws what is under it, `markdown` names its Markdown so that it is parsed ahead. A call is a closed line, also while it runs, until the reader opens it. A body that can be many screens long and grows while it is read, as `spawn`'s, is `parts` instead of `body`: rows of the list in one card, so what is out of sight isn't drawn, and what is in sight stays in place. Each family has its file: `builtin`, `file_edits`, `subagent`, `web_access`, `mcp`; `custom_messages` draws the messages of extensions. `parts.rs` has what bodies share: sections, output, errors, Markdown that scrolls in a box, notes. A subagent's calls are lines of their own tools, without a body, as on the web.
- A body is drawn anew at every frame and holds nothing itself. `Body` reaches what outlives a frame: what is open in it (`is_open`, `set_open`), its Markdown, and what is costly to make (`keep`, `keep_text`; `keep_grown` makes it from the one before), which is dropped when the row changes or goes out of sight. Images go through it: decoded in the background at the size shown, only while in sight.
- Plain text of any length (code, output, diffs, thinking, attached files, agents' logs): `views/lines.rs` (`Lines`) finds where every line wraps when the width changes, so the height is right from the start, and lays out only the lines in sight. So nothing is cut. The text joins the window's selection by offsets, so what is copied reaches past what is in sight and has no line numbers. Of a text that grows, only what is new is laid out (`Lines::grown`). `views/syntax.rs` finds its colours and those of code in Markdown in the background; colours never change a height. Characters that don't show are drawn as escapes, and copied as they are. `tools/file_edits/diff.rs` makes `Lines` of a patch, parsed by `patch.rs`. The kit's `Diff` scrolls on its own in a fixed height, with a look that can't be changed, so it doesn't fit a row.
- What scrolls inside a row is in a `ScrollBox` (`views/scroll_box.rs`): a turn of the wheel belongs to what it starts to move, the box or the transcript, and doesn't pass from one to the other. An element with `overflow_y_scroll` would move both. Markdown over 8 KB is laid out only where it is in sight, by a list of the kit that takes every turn of the wheel: `ScrollBox::of_list` scrolls that list itself, and hands the transcript's turns on.
- What opens in the browser: the URLs come from tools, extensions, answers and fetched pages. `WebUrl::parse` (`web_url.rs`) allows http(s) and nothing else, and no URL that is written to look like another's; the host shown and the URL opened or fetched both come from it. Markdown also allows `mailto:` (`opened` in `views/markdown.rs`, asked when a link is drawn and again when it is clicked). Commands, paths and names go on a line through `visible.rs`, which shows marks of direction and other invisible characters as escapes.
- Time in the transcript: a row that shows something going on asks to be drawn again when the second passes, and the working dots move with it. Only rows in sight ask, so nothing is drawn for what is out of it, or idle.
- `views/dock.rs`: from top to bottom, the queue, widgets and statuses, the agent's state, a dialog or the composer, widgets. While a dialog or the trust prompt waits (`Store::is_asking`), it takes the composer's place, and the session menu is off.
- Focus: opening a conversation focuses its composer; a question takes the focus from it; a modal dialog keeps it from both. A dialog that takes the focus from a text field takes no keys until none came for 0.6 s, so typing doesn't answer it. When the focused element goes, `Dock::take_focus` gives the focus to the question waiting, else to the composer. Popovers restore what had it before.
- Escape belongs to what has the focus, and does one thing: clears a search, closes the popover, the completions or the modal dialog, cancels the extension's dialog, or, in the composer, stops the run. The composer's keys are bound around its input only, so the model picker inside its card has its own.
- `overview.rs`: the sidebar's rows, their order, titles and statuses, without UI. `views/session_list.rs` lists them and opens and closes conversations; `views/project_picker.rs` starts them.
- `notifications.rs`: which change notifies, its wording and the badge's count, without UI. `notifier.rs` applies it, and withdraws a conversation's notification once it is on screen in the active window; `macos.rs` has what gpui lacks.
- Look: the web client's layout and colours with gpui-kit's controls.

## Working on it

- `cargo test --release`, `cargo clippy --release --all-targets`, `cargo fmt` in `packages/desktop`; Rust comes from mise.
- `.github/workflows/desktop.yml` runs these three on macOS for every pull request, and push to main, that touches the client or what its tests run: the server, the protocol, the harness, fake pi.
- Test against the e2e harness (fake pi), never the real server: it has live sessions. `node dev/harness.ts [<fixture>[@<speed>] …]` starts one with a conversation per fixture and prints its URL and agent ids; `tests/harness/mod.rs` does it from Rust, for `tests/api.rs` and `src/app/tests.rs` (the window, headless; `flows.rs` has what crosses features), and ends it with the test process, however that ends. Don't run `e2e/global-setup.ts` for this: it rebuilds `packages/web/dist`.
- `dev/everything.jsonl` has every kind of message, tool and divider, and a run with most of them: what to look at after a change to what they share.
- Tests that need the server to be at some point hold its events there (`Proxy::stall_after`, `let_through`), instead of racing a recording that plays at some speed. Their timeouts only keep them from hanging. To see that none depends on time, run them with all cores busy.
- `dev/spawn-<mode>.jsonl` have finished, failed and running calls of `spawn`; `node dev/spawn-load.ts parallel|ultraspawn` prints a long run to measure with.
- UI checks: build with `--features gpui-kit/driver,gpui-kit/driver-in-release` into another `CARGO_TARGET_DIR`, run with `GPUI_KIT_DRIVER=stdin` (or `socket:<path>`), and send `click 150 50`, `click label:Save`, `type text`, `key cmd-a`, `resize 800 600`, `appearance dark`, `screenshot /tmp/x.png`, `quit`. Look at the screenshots, light and dark, down to 800x600.
- Notifications need a bundle: `dev/bundle.sh` makes `target/Pi Code.app`. The plain binary, or an app under `/tmp`, runs without them. The Dock badge works in the plain binary; in the app it needs the notification permission, asked for at the first notification.
- `--data-dir <folder>` moves what the app writes (drafts, the window's place, `logs/`); always pass it with a test server. Nothing is written in tests, which don't set `DataDir`.
- What costs is drawing: every update draws the window, so the store applies them at most 30 times a second. While it is drawn, macOS keeps over 100 MB of graphics memory for it, returned some seconds after the last frame: nothing may draw an idle window, which is why the caret stops blinking after 5 s. Measure with `ps -o time` and `footprint` on a release build, against `long-stream@1`, with the window in front.
- gpui-kit is pinned at 1.1.0; its source is in `~/.cargo/registry/src`.

## Phase 1 — usable daily (done)

- Commands: every route the client uses, with the contract's error codes; the conversation on screen is acked as `LiveRegistry.show`, `ack` and `resume` do.
- Composer: send, steer, queue, stop, Stop & edit; a draft per agent (a session resumed after being closed is another agent, without the draft, as on the web); prompt history; `set_editor_text`; images and files pasted, dropped or picked; completion of slash commands and `@file`.
- Dialogs with countdowns, the trust prompt, exited agents with stderr and restart, notices, widgets, statuses, the window's title.
- Model and thinking picker, context meter, session menu (fork, clone, rename, compact, new conversation, restart, close, stop).
- Sidebar: Needs you, Active and Past, search, project picker, resume, close, the connection.
- Notifications and the Dock badge on finished, failed and input.

What it leaves out, besides the later phases:

- `/tree` and `/diff` only say that they aren't available (3 and 4). References in the composer aren't coloured or deleted whole, and the PRs a message names don't open (3).
- A conversation closed elsewhere gives way to the start screen, without the web's "Conversation closed" and Reopen; its session is under Past.
- During a dialog the transcript can still be scrolled and read; on the web the whole column is inert.
- Two instances with the same data folder share its files (drafts, place) without reading each other's changes: the last one to write wins.
- In a window narrower than 960px the context meter shows only the percentage; its stats have the rest.

## Phase 2 — the transcript (done)

What the web client shows, as `docs/design/09-ui-overhaul.md` ("Transcript") describes it, but in a single mode, without its density setting: every step is one closed line, edits and running commands included, and a finished turn's steps fold into "Worked". Nothing opens on its own, but the output of the user's own `!` commands. E1 comes first and alone; E2–E5 are independent of each other.

### E1 — Turns, rows and renderers (done)
- `web/src/store/turns.ts`, `transcript/{grouping,live-steps,entry-view}.ts`, `store/tool-status.ts`, without UI: turns, steps, exploration groups, tool status.
- List rows are a flat projection of the turns, never a whole turn per row: a turn can be hundreds of steps. A finished turn's work folds into "Worked"; what is folded has no rows.
- One module per kind of row, the shared step line and card, a renderer per tool with the generic one as fallback, thinking, the turn's footer, the live status phrase.

What it leaves out: the shimmer, the entrance and the height animations (they redraw the window at the display's rate); entry labels; Review changes in the files card (3).

### E2 — Built-in tools (done)
- `web/src/tools/{builtin,file-edits}.tsx`, `components/diff/`: `read`, `bash`, `grep`, `find`, `ls`, and diffs for `edit` and `write`.
- Unlike the web: `read` has line numbers and wraps, a strip says how many lines a patch leaves out instead of `@@`, a diff opens whole, whatever its size, and the output of a running command follows its end.

What it leaves out: selecting lines by their numbers and expanding the context around a hunk (3).

### E3 — Subagents (done)
- `web/src/tools/subagent.tsx`, `lib/subagent-details.ts`.
- Sixteen agents with fifty calls each, six updates a second of up to 1 MB: 4% of a core with the row closed, 5–7% open; an ultraspawn of thirty: 2% and 3%. Settled, 89–101 MB.
- Unlike the web: a script's logs open in place instead of scrolling in a box of 240px, what runs has the working dots instead of a spinner, and the names of agents are on the label column.

### E4 — Web, MCP and extension messages (done)
- `web/src/tools/{web-access,mcp,custom-messages}.tsx`, with the curator's Review button.
- Results and pages of over 8 KB are in a box of a fixed height; shorter ones are as high as they need, up to it.
- `dev/web-tools.jsonl` has a call or message of each kind, and a search that waits for its curator.

### E5 — Messages (done)
- Attached files, skills and pull requests in user messages, images that open over the window, references, code blocks with copy, tables, images in Markdown, dividers.

What it leaves out: line references don't open yet (3); emphasis and links that aren't closed yet show their marks while they stream; the colours of code are the kit's (5).

### What the phase leaves out

- Links on titles and hosts in web results can't be selected.
- A list in an answer starts at the column's edge instead of the label column: the kit has one indent for all levels.
- A paragraph with a reference costs some 15 µs at every frame, in sight or not: the kit lays it out anew each time.

## Phase 3 — review

The review pane beside the transcript, as `docs/design/07-code-review.md` and `10-pr-review.md` describe it for desktop, and references that open in it. R1 comes first and alone; R2–R5 are independent of each other; R6 joins them.

Decided for the whole phase:

- The pane and the conversation share the room beside the sidebar equally, and the split can't be moved. In a window narrower than 1024px the pane takes the conversation's place; closing it, or adding a reference, brings the conversation back.
- Every file starts expanded and no diff waits behind "Show anyway", whatever its size: only the lines in sight are laid out. The web's limits are for views that are mounted whole.
- Context expands in Changes as well as in PRs, by 40 lines, and the file is read when it is asked for. Lines that don't fit the hunks around them, as the file changed since, load the diff again instead.
- A reference in the composer is one unit: coloured, deleted whole, and the caret doesn't go into it.
- Sending a message that names pull requests opens the pane on the last one, as on the web.
- Nothing is drawn while the pane is open and nothing changes, and a streamed word doesn't render the pane.

### R1 — Foundation
- Stream: `prs` of the baseline and its frame; a git status read as null apart from one not read yet; a signal at every `git_status` and snapshot, changed or not.
- `api.rs`: `git/diff`, `git/branches`, `git/fetch`, `files/content`, and the routes of `prs`.
- `refs.rs`: what a line reference says, `format_code_ref`, the numbers a message names, compared with the protocol's by the oracle. `Drafts::insert_reference`.
- `review.rs`: the pane's state by conversation, and what opens it. An open pane and its tab are kept across launches.
- `views/lines.rs`: a click or a drag on the line numbers, marked lines, the place of a line, the size of the text.
- `views/review.rs`: the pane with its tabs, the Review toggle in the header, and the stack of files under sticky headers that Changes and PRs share. The transcript keeps its place when its width changes, and a text selection stays on its side.
- `dev/harness.ts`: a folder with changes, branches and an origin, and one with pull requests and a fake `gh`.

### R2 — Changes
- Uncommitted and Branch, the base's picker, Include uncommitted, Fetch, the totals, the file list, the empty states and errors.
- Loaded again at every `git_status`, without losing the reader's place or what is collapsed. Expansion of the context around hunks, for PRs too.

### R3 — Files
- The search, and the viewer of a file on disk or in a commit: its lines marked and scrolled to, references from it, and a message for each file that can't be shown.

### R4 — Pull requests
- Tabs with their state and a close button; the header with Refresh and Outdated; the description; the diff between the pinned commits; polling.
- The pull requests that a sent message names.

### R5 — Composer and transcript
- References in the composer. References to lines and pull requests that open from answers and user messages.
- Selecting lines in the diffs of the transcript; the rows of the files card and its Review changes; `/diff`; Review changes in the session menu.

### R6 — Together
- What crosses the parts, tested in the window; reviews; measurements, also of `long-stream@1` with the pane open on a large diff.

## Later phases

4. Navigation: sidebar groups, pins and filters, palette, keyboard (`docs/design/10-keyboard.md`), `/tree`, worktrees, delete.
5. Finish: themes, settings, outline, signed `.app` with an icon.
