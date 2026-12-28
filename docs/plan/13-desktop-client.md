# Plan — native desktop client

`packages/desktop`: a gpui (Rust) client for macOS with everything the web client does on desktop. The web client stays, for the phone and the browser.

Why native: streaming the same conversation takes 16% of a core against 40–47% for the web client in its own Edge, and 94–102 MB settled against 89–112 MB for the page alone. Idle it takes no CPU and 64–81 MB.

Out of scope: phone screens, share target, service worker, web push. Notifications come from `agent` frames, so they only arrive while the app runs.

## Architecture

- `protocol.rs`, `live.rs`, `session.rs`: port of `packages/protocol`. The server and every client must reduce events identically; `tests/oracle.rs` runs the TypeScript reducers and compares every step. A change to `live.ts` or `caches.ts` needs the same change here.
- `api.rs`: one method per route (`web/src/lib/api.ts`). Each request runs on its own thread and returns a future to await in `cx.spawn`; dropping its task drops the answer. Non-GET requests need `Origin` (the server's own URL) and `Content-Type: application/json`, even without a body. Diffs and files go with the `Etag` of the one shown, and their answer is `Revalidated`: `Unchanged`, or a new value with its own. So one that is the same is neither read nor drawn again.
- `client.rs`: snapshots and the SSE stream, on threads, decoded there, one channel to the UI. An event that can't be read counts as missed: the snapshot is fetched again. A snapshot that can't be read shows its error, with a retry.
- `json.rs`: every decode of the server's JSON goes through it: pi's cut texts can hold half a surrogate pair, which serde refuses.
- `log.rs`: failures, on stderr and in `~/Library/Logs/Pi Code/desktop.log`, which starts over at 1 MB and keeps one before it. `Api::call` logs every request that fails, as route and kind (`ApiError::kind`), without the query. Nothing written, sent or read goes in: errors of serde and messages of panics can quote it, so only their kind and place do. Panics have a backtrace, for which the binary keeps its symbols (9 MB).
- `turns.rs` and `turns/`: the transcript as turns of steps, without UI: exploration groups, the fold of a finished turn, its stats, the status of a call, what is in flight and what the agent is doing. A port of the web's `store/{turns,tool-status}.ts` and `transcript/{grouping,live-steps,entry-view}.ts`, compared by the oracle too. `Turns::sync` brings them up to the session and says from which turn they changed.
- `tool_result.rs`: a result's texts (shared, not copied; each has an `id`, which stands for it in a row's `version`), images (the bytes of the file) and `details`, of which only the fields a renderer reads are kept: `fields` lists them by tool, `custom_fields` by type of extension message. `subagents.rs` reads those of `spawn`: of an agent's conversation, its calls, how they went and its last text.
- `rows.rs`: turns → list rows, a flat projection: a row per step or group of steps, or per part of a body that has them, and for a finished turn "Worked", its final text, the files and the footer. What is folded or closed has no rows. A block keeps its key from streaming to committed, so its view and height survive the commit; a row's `version` changes whenever its height may. Of a `!` command that isn't committed, the last 64 to 128 KB are shown; pi keeps as little of its output.
- `store.rs`: the `Store` entity: agents, sessions, branches, connection, open conversation, and acks. Views hold it and send commands through `store.api`. A message that ended is taken in along with its entry, which the server sends right after it: between the two, nothing shows it. It notifies when the open conversation changed, which is with every streamed word, and emits `OverviewChanged` for the rest: a view listens to what it shows. What the review pane follows are events too: `Switched` (another conversation), `PrsChanged` (its pull requests, which the store holds by session file), and `ReviewStale` at every `git_status` and snapshot, changed or not, as files change without the status. Once a conversation shows pull requests, the store asks the server to look for new commits in them.
- `store/navigation.rs`: what the lists do: open a conversation by what it is by then, start one, close, delete, make and remove a worktree. It goes on when the view that asked is gone, and one conversation is opened at a time. What was asked for before the user went to another conversation doesn't open over it. A conversation closed here gives way to the start screen, one that went otherwise to "Conversation closed" (`closed`); resumed from there, it gets the draft of the agent that is gone. Nothing is opened or started in a worktree while it is removed, nor a conversation while it is closed or deleted (`is_leaving`, `is_being_removed`): its row, label, buttons and items are off meanwhile. `Started` tells of a new conversation once it is on screen, for the window to open its review.
- `store/sidebar.rs`: pins and collapsed groups, which every client shares. A change shows at once and is undone when it is refused; one request is on its way at a time. The server tells of a change in the stream before it answers, but over another connection, so the answer can be here first: until the stream has the change, what it says is older, and the change stays over it. A stream that was asked for after the answer has the word from its baseline on, as another client may have undone the change while there was none. An answer or a frame that changes nothing is told to nobody.
- `overview.rs`, in the library, without UI: the conversations in groups of folders and repositories, Needs you and Active, the numbered running ones, titles and statuses, and the sidebar as a flat list of items with keys (`overview/items.rs`). A port of the web's `listing-groups.ts`, `sidebar-model.ts` and `sidebar-list.ts`, compared by the oracle on random overviews (`oracle/overview.ts`; more with `OVERVIEWS=5000`). The store makes it once after each `OverviewChanged`.
- `tree.rs`, in the library: a session's entries as the rows of its tree, a port of the web's `tree-model.ts`, compared too (`oracle/tree.ts`).
- Recent conversations: the store keeps the last 7 left, whole and paused, without following their events. Opened again, one is shown as it was and the stream replays what it missed from its `seq`, or sends `resync` and a snapshot replaces it. Until then it is `behind`: it takes no message or answer, as what it shows may be over. One takes about as much memory as the JSON of its snapshot: seven of 500 entries, each with 11 MB of tool results and images, take 80 MB.
- `drafts.rs`: the `Drafts` entity (`store.drafts`): composer text, selection and attachments per conversation. Whatever else puts text in the composer goes through it (`replace`, and `insert_reference`, which can be undone). Apart from the store, so typing re-renders nothing else. A message being sent stays in its file until the server has it; one that fails goes back ahead of the draft.
- `data_dir.rs`: the files the app keeps, one per server and purpose (`drafts`, `places`, `reviews`), written whole and renamed into place. `preferences.json` is one for all servers.
- `preferences.rs`: the `Preferences` entity (`store.preferences`), what the user chose for the app: the theme (as macOS, light or dark), the palette, the size of the text of diffs, and whether agents notify. `app::follow_theme` shows the theme and the palette. Without notifications the Dock badge still counts.
- `palettes.rs`: the web client's palettes, light and dark, but for Galaxy, whose glow gpui can't draw, and GPUI, the kit's own colours. `palettes.json` has the colours, written by `node oracle/palettes.ts > src/palettes.json` from the web's `index.css` and `palettes.css`; the oracle fails when they differ. The kit's theme gets those it knows, and derives the rest; `views/look.rs` has the others by role. Of code, the kit's highlighter tells other parts apart than the web's, so a word can have another of the ten colours.
- `place.rs`: the window's bounds, on which display and whether it fills it, and the open conversation, recorded as they change. `app::open` opens the window there. The conversation waits in the store (`restoring`) for the first baseline, which says whether its agent is still there; it is acked only in an active window. For its first three seconds on screen the file says that it is being opened (`opening`): an app that ended meanwhile starts without it.
- `refs.rs`: references to lines and pull requests in text, how one is written and which pull requests a text names: a port of the protocol's `code-refs.ts` and `pr-refs.ts`. The oracle compares them on the protocol's own cases and random texts (`oracle/refs.ts`; more with `ROUNDS=1000000`).
- `review.rs`: the `Review` entity (`store.review`), without UI: by conversation, whether its pane is open and on which tab, what Changes compares, the search and the file of Files, the hidden branches of the tree, the pull requests being opened, and how many files changed. It emits `ReviewChanged` with the part that did. Only open panes and their tabs are written, and pruned with the drafts. `review/opening.rs` has what opens it, as methods of the store: a reference, the changes, a pull request, those that a sent message names.
- `user_message.rs`, `slash.rs`, `attachments.rs`: what a prompt is made of. `views/composer/`: the composer, its completions, its references and the client's own slash commands. `composer/references.rs` finds the references in the text after every change and makes units of them, which the kit's input deletes whole and moves the caret over. The draft, what is copied and what is sent are the text alone. While an input method composes, or the caret is in one, they stay as they are.
- `conversation.rs`: the open conversation's session, turns, rows and list. The rows are made anew from the first turn that changed, and the list is told exactly which differ; never reset it on an event. When the row at the top of the viewport goes, as when a turn folds, the next one that stays is pinned: the transcript lays out what is above it before it draws. It also holds what the reader opened (`opened`), what rows in sight made to draw themselves (`kept`), the parts of finished calls (`KeptParts`), and the views of the texts that stream and of the long ones near the viewport: `TextView` parses over 4 KB in the background, so these are parsed ahead, and the list doesn't record a row's height before (`is_measurable`).
- The end of the transcript: the list follows it until the reader scrolls up, and again once they scroll down to within 80px of it, as `use-stick-to-bottom.ts` does (`Conversation::is_at_end`). In between, `views/jump_to_end.rs` shows the button that leads back, and whether something arrived since (`has_news`). It lies over the transcript, beside it in the tree: a child that changed would render the cached view around it.
- Selecting text: the kit's window-wide selection joins `TextView`s and the plain texts (user messages, `Lines`, and `selectable` in `views/blocks.rs`) in paint order, and ⌘C copies it wherever the focus is, unless a text field has a selection of its own. It ends when the row it started or ended in is scrolled out of sight, as the list drops that row. It stays on the side it started on, the conversation or the review. The kit knows the order of the texts only from a frame that paints them all, so a text that comes into the window draws all of it once, the cached views too; a word added to it doesn't.
- `session_actions.rs`: what the session menu, its dialogs, the model picker and the slash commands do to a session, with errors as notifications.
- `views/`: `sidebar`, `header`, `transcript`, `dock` and the review pane, each an entity. `app.rs` only composes them. Every frame renders all but the cached ones, which are those with a fixed size: the sidebar, the header, the transcript and the pane. `views/mod.rs` has what they share: the column, the raised card, status colours as text, errors.
- `views/panels.rs`: the widths of the sidebar, 280px or 80px as a strip, and of the room beside it, which the conversation and the pane share equally. In a window narrower than 1024px the pane is in the conversation's place; closing it, or adding a reference, brings the conversation back, and each question that comes up closes it. What depends on the room asks `main_width`, not the window. When the width changes, the transcript keeps its place in proportion to the height of the row at the top.
- `views/title_bar.rs`: the window has no title bar of its own. Its buttons are in the sidebar's first row, and the 52px at the top move the window, and zoom it at a double click, where there is no control. One such row lies under the whole width; the sidebar has another, as it takes every press on it.
- `views/sidebar.rs`: the list, or the strip while it is closed. The first heading is in the row of Search and New conversation, and is that of the section at the top of the list: none among the groups. `sidebar/rows.rs` has the items in gpui's list: every height is known, so only what is in sight is drawn, what is in sight stays there when others come and go, and the item with the focus is drawn wherever it is. An element goes by its item's key, so a click whose item moved away does nothing. `row`, `labels` and `strip` draw them.
- `commands.rs`: the commands with their titles, sections and keys, and `run`, which the shortcuts, the palette and the buttons share. `keymap.rs`: ⌘K, the leader, as a state machine over keys, without UI. Letters go by what they type, digits and brackets by their place on the keyboard (`macos::pressed_key`). ⌘Q and ⌘, are the menu's (`app::init`). ⌘Q works over a dialog too; ⌘, opens the settings only where nothing is open over the window. ⌘R and ⌘K R open and close the review pane; the web client has no keys for it. Open file has no keys, so only the palette lists it.
- `views/keyboard.rs`: gives every key of the window to the leader first, and shows the pill. The repeats of a held Escape or Enter go to nobody: what the press did can have moved the focus to where they would stop a run, send or confirm. gpui doesn't tell the repeats of Escape, so `macos::pressed_key` does. Only ⇧Enter repeats, in a text of several lines, and an input method that composes has its keys. While an input method composes, the keys are its own; while the leader waits, no text field takes text, so the method doesn't get the next key. `OnlyDialog` is a dialog that its own key closes: the palette and the help (`shortcuts_help.rs`).
- `views/palette.rs`: the palette, with `palette/search.rs` for what a query finds. What is picked is a conversation, a folder or a command. The highlight stays on it when the list changes and goes with it, so Enter opens nothing in its place.
- `views/settings.rs`: the dialog of the settings, which also says which server the app is connected to and the versions of the app and of pi.
- `views/confirmation.rs`: the question before something is lost, for `delete_dialog.rs` and `worktree_dialogs.rs`. It can come up while the user does something else, so it can only be cancelled until no key came for 0.6 s, also once a dialog over it is closed, and Enter confirms only on the button. A dialog closes itself by its id (`OwnDialog`), never the one on top.
- `views/review.rs`: the pane: its tabs, the size of the text, Refresh, Close. A tab is an entity with `TabView`, made when it is first shown and gone with the conversation. The pane has it read what it shows then, and again when `ReviewStale` or `PrsChanged` made that stale. Changes is read behind another tab too, for the count in the header. Nothing in the pane moves while something is read, and Refresh is off only for what it asked for, as the tabs also read on their own after every run. What was read stays when it can't be read again, under a line that says so with a Retry (`reload_error`), unless the server says something of it (`ApiError::is_answer`), such as that the file is gone. `review/`: `changes`, `files`, `tree` and `pr`; `states` (loading, empty, errors), `file_row` (badge, path, counts) and `references`, from picked lines to the composer.
- `views/review/stack.rs` (`FileStack`): the files of a diff under sticky headers, for Changes and pull requests. It is one list: what the tab puts first (`set_lead`), the names, and a header and the lines of each file. Patches are read in the background, and every height is known, so only what is in sight is drawn. Before anything changes, the lines in sight are noted, and the first that is still there is put where it was: at another diff, width, size of text, or height of what is above (`remeasure_lead`, which a tab has to call, as the list doesn't measure what is out of sight). A file with the same patch keeps its lines, and while the files are the same ones only those with another patch are measured again. A file goes by its path, and by whether it is deleted: one that was taken out of git and is still on disk is there twice.
- `stack/context.rs`: a patch with more of the file around its hunks, without UI, compared with applying the patch on random ones. `stack/expansion.rs` has the buttons in the strips and reads the file at the first click: from disk, or at the commit of the new side. A file that doesn't fit the hunks changed since, so the diff is read again instead.
- `views/review/files/`: `search`, `viewer`, and `moves`, which finds where the lines went when the file on disk changed, so that the place and the mark stay on them.
- `views/transcript.rs`: the list, what is parsed ahead, and `RowContext`, which every row is drawn with. `views/transcript/`: a module per kind of row. Shared with the tools: `views/look.rs` (sizes and colour roles), `step_line.rs` (the one-line row and the working dots), `tool_line.rs` (a call's step line, also for calls nested in a body), `blocks.rs` (the card of a body, selectable text), `markdown.rs` and `images.rs`.
- `views/markdown.rs`: Markdown in the web's typography, on the kit's `TextView`. `MarkdownView` is a text's parsed state; the conversation holds those of streaming and long texts. The extensions of `TextView` see single nodes, so `markdown/source.rs` rewrites the text before: line breaks become hard ones, and references code spans, which `markdown/inline.rs` draws as chips that open in the pane. Code and HTML it has to leave as they are, so `markdown/blocks.rs` tells them from text line by line, exactly as the kit's parser does: the tests compare the two on random texts, more of them with `ROUNDS=1000000`. A text that grows has to give Markdown that grows, or `TextView` parses it whole at every word: a word that may become a reference is held back until it is complete. Code is coloured in the background once its fence closes (`markdown/code.rs`). In user messages, which are plain text, `views/ref_text.rs` lays links over the places of the references.
- Depth: the parser and the kit call themselves for what is within something else, on workers with 512 KB of stack, and a text can be anyone's. `source.rs` escapes the marks of more than 20 quotes and lists in each other and of more than 400 openings of emphasis in a paragraph; `markdown/nesting.rs` shows as it is written what still has more than 48 levels. Its test measures the stack of everything that can be in itself, at 10,000 levels: half of it at most.
- Images named in Markdown are fetched only on a click and only over HTTPS (`views/images.rs`), with macOS's own client (`macos::download`), which counts bytes as they come and refuses to be led elsewhere. The last 64 MB are held. An image that comes changes the height of its text, also out of sight: `observe_fetched` tells. Images are decoded one at a time, none of more than 64 megapixels. `TextView` would fetch the ones that `inline.rs` doesn't take, so its `image_source` always fails.
- A long message shows its first 8 KB; opened, the rest follows in rows of its own (`RowKind::MoreOfUser`), so only what is in sight is laid out.
- `tools.rs`: a `ToolRenderer` per tool, named in `renderer`; without one, `tools/generic.rs`. `label` says what the line shows, `body` draws what is under it, `markdown` names its Markdown so that it is parsed ahead. A call is a closed line, also while it runs, until the reader opens it. A body that can be many screens long and grows while it is read, as `spawn`'s, is `parts` instead of `body`: rows of the list in one card, so what is out of sight isn't drawn, and what is in sight stays in place. Each family has its file: `builtin`, `file_edits`, `subagent`, `web_access`, `mcp`; `custom_messages` draws the messages of extensions. `parts.rs` has what bodies share: sections, output, errors, Markdown that scrolls in a box, notes. A subagent's calls are lines of their own tools, without a body, as on the web.
- A body is drawn anew at every frame and holds nothing itself. `Body` reaches what outlives a frame: what is open in it (`is_open`, `set_open`), its Markdown, and what is costly to make (`keep`, `keep_text`; `keep_grown` makes it from the one before), which is dropped when the row changes or goes out of sight. Images go through it: decoded in the background at the size shown, only while in sight.
- Plain text of any length (code, output, diffs, thinking, attached files, agents' logs): `views/lines.rs` (`Lines`) finds where every line wraps when the width changes, so the height is right from the start, and lays out only the lines in sight. So nothing is cut. The text joins the window's selection by offsets, so what is copied reaches past what is in sight and has no line numbers. Of a text that grows, only what is new is laid out (`Lines::grown`). `views/syntax.rs` finds its colours and those of code in Markdown in the background; colours never change a height. Characters that don't show are drawn as escapes, and copied as they are. A row has 4 KB at most, as a character with marks without end doesn't wrap. `views/diff.rs` makes `Lines` of a patch, parsed by `patch.rs`, on any thread. A hunk whose header can't be read, or says that it is longer than it is, ends at the first line without a sign, which can be the next header. The kit's `Diff` scrolls on its own in a fixed height, with a look that can't be changed, so it doesn't fit a row.
- Picking lines (`lines/picking.rs`), where a view has `on_pick`: a click on a number picks its line, a drag a range on the side of the line it began at, and past the edge it scrolls whatever the lines are in. The text beside the numbers is selected as any other. `top_of` says where a line is before it was ever drawn, `marked` marks some, and `strip_buttons` puts buttons in the strips between hunks.
- What scrolls inside a row is in a `ScrollBox` (`views/scroll_box.rs`): a turn of the wheel belongs to what it starts to move, the box or the transcript, and doesn't pass from one to the other. An element with `overflow_y_scroll` would move both. Markdown over 8 KB is laid out only where it is in sight, by a list of the kit that takes every turn of the wheel: `ScrollBox::of_list` scrolls that list itself, and hands the transcript's turns on.
- What opens in the browser: the URLs come from tools, extensions, answers and fetched pages. `WebUrl::parse` (`web_url.rs`) allows http(s) and nothing else, and no URL that is written to look like another's; the host shown and the URL opened or fetched both come from it. Markdown also allows `mailto:` (`opened` in `views/markdown.rs`, asked when a link is drawn and again when it is clicked). Commands, paths and names go on a line through `visible.rs`, which shows marks of direction and all else that Unicode leaves out of sight as escapes, but for what is a part of an emoji.
- Time in the transcript: a row that shows something going on asks to be drawn again when the second passes, and the working dots move with it. Only rows in sight ask, so nothing is drawn for what is out of it, or idle.
- `views/dock.rs`: from top to bottom, the queue, widgets and statuses, the agent's state, a dialog or the composer, widgets. While a dialog or the trust prompt waits (`Store::is_asking`), it takes the composer's place, and the session menu is off.
- Focus: opening a conversation focuses its composer, and opening the pane, as a new conversation does, or a reference leaves the focus there; the search of Files and the tree take it when their tab is picked, and that search also with Open file; a question takes the focus from it; a modal dialog keeps it from both, and an open menu or popover from a question that comes up. A click in the sidebar leaves it where it is, and so does closing the sidebar, unless it was in there. A dialog that takes the focus from a text field takes no keys until none came for 0.6 s, so typing doesn't answer it. When the focused element goes, `Dock::take_focus` gives the focus to the question waiting, else to the composer. Popovers and dialogs restore what had it before.
- Escape belongs to what has the focus, and does one thing: gives up the leader, clears a search, leaves that of Files for the composer once it is empty, and the tree at once, closes the popover, the completions, the palette or the modal dialog on top, cancels the extension's dialog, or, in the composer, stops the run. With the leader pressed, it closes the palette too. The composer's keys are bound around its input only, so the model picker inside its card has its own.
- `views/project_picker.rs`: starts a conversation, in a known project, those of a repository together (`project_picker/groups.rs`), or in any folder by its path. `views/closed.rs`: "Conversation closed" with Reopen.
- `notifications.rs`: which change notifies, its wording and the badge's count, without UI. `notifier.rs` applies it, and withdraws a conversation's notification once it is on screen in the active window; `macos.rs` has what gpui lacks.
- Look: the web client's colours with gpui-kit's controls. The sidebar, the page and the review pane are flat, each in its own colour of the palette, instead of panels over a backdrop.

## Working on it

- `cargo test --release`, `cargo clippy --release --all-targets`, `cargo fmt` in `packages/desktop`; Rust comes from mise.
- `.github/workflows/desktop.yml` runs these three on macOS for every pull request, and push to main, that touches the client or what its tests run: the server, the protocol, the harness, fake pi.
- Test against the e2e harness (fake pi), never the real server: it has live sessions. `node dev/harness.ts [<fixture>[@<speed>] …]` starts one with a conversation per fixture and prints its URL and agent ids; `tests/harness/mod.rs` does it from Rust, for `tests/api.rs` and `src/app/tests.rs` (the window, headless; `flows.rs` has what crosses features), and ends it with the test process, however that ends. Don't run `e2e/global-setup.ts` for this: it rebuilds `packages/web/dist`.
- `review[:<fixture>]` is a conversation in a repository made for the review (`dev/review-repo.ts` describes it): a feature branch, changes of every kind, an `origin`, and pull requests #7 open, #8 merged and #9 closed, for which `dev/gh.ts` answers in the place of `gh`. `node dev/push-to-pr.ts <cwd> 7` pushes to one, which makes it outdated. Its commits have the same ids every time. Every git of the harness and of the tests has an empty folder as its home, so the developer's `~/.config/git` changes nothing. From Rust: `Conversation::git`, `push_to_pr` and `edit_pr`. `src/app/tests/review.rs` has the helpers that open the pane, pick lines and scroll; `review/flows.rs` has what crosses its parts.
- `chat[:<n>]`, `past-session:<n>`, `tree`, `layout[:<fixture>]` and `dot-worktrees` have real session files, by the server's mini-pi, so their conversations can be deleted, resumed, forked and started: running ones in a folder, past ones, one with branches, and repositories with worktrees and an origin. mini-pi answers whatever is sent; `fail`, `hang` and `crash` end otherwise (`dev/harness.ts`). `src/app/tests/navigation.rs` has what crosses the parts of navigation, `leaving.rs` what is off while something goes, and `held_keys.rs` the keys that repeat.
- `dev/everything.jsonl` has every kind of message, tool and divider, and a run with most of them: what to look at after a change to what they share.
- Tests that need the server to be at some point hold its events there (`Proxy::stall_after`, `let_through`) or a request (`hold`), have it fail (`fail`) or the stream lost (`refuse_streams`), instead of racing a recording that plays at some speed. Their timeouts only keep them from hanging. To see that none depends on time, run them with all cores busy.
- `dev/spawn-<mode>.jsonl` have finished, failed and running calls of `spawn`; `node dev/spawn-load.ts parallel|ultraspawn` prints a long run to measure with.
- UI checks: build with `--features gpui-kit/driver,gpui-kit/driver-in-release` into another `CARGO_TARGET_DIR`, run with `GPUI_KIT_DRIVER=stdin` (or `socket:<path>`), and send `click 150 50`, `click label:Save`, `type text`, `key cmd-a`, `resize 800 600`, `appearance dark`, `screenshot /tmp/x.png`, `quit`. Look at the screenshots, light and dark, down to 800x600.
- Notifications need a bundle: `dev/bundle.sh` makes `target/Pi Code.app`, with the web client's icon (`dev/icon.ts`). The plain binary, or an app under `/tmp`, runs without them. The Dock badge works in the plain binary; in the app it needs the notification permission, asked for at the first notification.
- `--data-dir <folder>` moves what the app writes (drafts, the window's place, open panes, preferences, `logs/`); always pass it with a test server. Nothing is written in tests, which don't set `DataDir`.
- What costs is drawing: every update draws the window, so the store applies them at most 30 times a second. While it is drawn, macOS keeps over 100 MB of graphics memory for it, returned some seconds after the last frame: nothing may draw an idle window, which is why the caret stops blinking after 5 s. Measure with `ps -o time` and `footprint` on a release build, against `long-stream@1`, with the window in front.
- gpui-kit is pinned at 1.1.0; its source is in `~/.cargo/registry/src`.

## Phase 1 — usable daily (done)

- Commands: every route the client uses, with the contract's error codes; the conversation on screen is acked as `LiveRegistry.show`, `ack` and `resume` do.
- Composer: send, steer, queue, stop, Stop & edit; a draft per agent (a session resumed after being closed is another agent; unlike on the web, it gets the draft when it is resumed from "Conversation closed"); prompt history; `set_editor_text`; images and files pasted, dropped or picked; completion of slash commands and `@file`.
- Dialogs with countdowns, the trust prompt, exited agents with stderr and restart, notices, widgets, statuses, the window's title.
- Model and thinking picker, context meter, session menu (fork, clone, rename, compact, new conversation, restart, close, stop).
- Starting a conversation with the project picker, resuming and closing one, the connection.
- Notifications and the Dock badge on finished, failed and input.

What it leaves out, besides the later phases:

- During a dialog the transcript can still be scrolled and read; on the web the whole column is inert.
- Two instances with the same data folder share its files (drafts, place) without reading each other's changes: the last one to write wins.
- Where the conversation is narrower than 680px the context meter shows only the percentage; its stats have the rest.

## Phase 2 — the transcript (done)

What the web client shows, as `docs/design/09-ui-overhaul.md` ("Transcript") describes it, but in a single mode, without its density setting: every step is one closed line, edits and running commands included, and a finished turn's steps fold into "Worked". Nothing opens on its own, but the output of the user's own `!` commands. E1 comes first and alone; E2–E5 are independent of each other.

### E1 — Turns, rows and renderers (done)
- `web/src/store/turns.ts`, `transcript/{grouping,live-steps,entry-view}.ts`, `store/tool-status.ts`, without UI: turns, steps, exploration groups, tool status.
- List rows are a flat projection of the turns, never a whole turn per row: a turn can be hundreds of steps. A finished turn's work folds into "Worked"; what is folded has no rows.
- One module per kind of row, the shared step line and card, a renderer per tool with the generic one as fallback, thinking, the turn's footer, the live status phrase.

What it leaves out: the shimmer, the entrance and the height animations (they redraw the window at the display's rate); entry labels.

Unlike the web: the latest line of a thought that goes on is beside "Thinking" instead of under it, so the working dots stay in place when it comes and goes.

### E2 — Built-in tools (done)
- `web/src/tools/{builtin,file-edits}.tsx`, `components/diff/`: `read`, `bash`, `grep`, `find`, `ls`, and diffs for `edit` and `write`.
- Unlike the web: `read` has line numbers and wraps, a strip says how many lines a patch leaves out instead of `@@`, a diff opens whole, whatever its size, and the output of a running command follows its end. The context around a hunk doesn't expand here, as on the web: no commit has what a call left.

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

What it leaves out: emphasis and links that aren't closed yet show their marks while they stream.

### What the phase leaves out

- Links on titles and hosts in web results can't be selected.
- A list in an answer starts at the column's edge instead of the label column: the kit has one indent for all levels.
- A paragraph with a reference costs some 15 µs at every frame, in sight or not: the kit lays it out anew each time.

## Phase 3 — review (done)

The review pane beside the transcript, as `docs/design/07-code-review.md` and `10-pr-review.md` describe it for desktop, and references that open in it.

Decided for the whole phase:

- The pane and the conversation share the room equally, and the split can't be moved.
- Every file starts expanded and no diff waits behind "Show anyway", whatever its size: only the lines in sight are laid out. The web's limits are for views that are mounted whole.
- Nothing is drawn while the pane is open and nothing changes, and a streamed word doesn't render the pane.
- What a tool, a file, a patch, a branch, a pull request or an error of git or gh says is anyone's text: names and paths go on a line through `visible.rs`, URLs through `WebUrl::parse`.

### R1 — Foundation (done)
- The stream's `prs` and three states of git, the routes, `review.rs`, the pane, `FileStack`, and lines picked by their numbers.
- Unlike the web: a window narrower than 1024px has no page for the review. The pane takes the conversation's place there.

### R2 — Changes (done)
- Uncommitted and Branch, the base's picker, Include uncommitted, Fetch, the totals, the empty states and errors.
- Unlike the web: the lines around a hunk are shown on a click, 40 at a time, in Changes as well as in pull requests. A strip says how many are left out instead of `@@`. The place, what is closed and what was expanded survive a reload.

Limits:

- A line that changed between two hunks since the diff was read shows as unchanged until the next reload: only the hunks are compared with the file.
- Whether a file goes on after its last hunk is known by the three lines of context after it. With `diff.context` under 3 in git's config, Changes doesn't offer the rest of the file. The diffs of pull requests don't follow that setting.

### R3 — Files (done)
- The search, and the viewer of a file on disk or in a commit, with the lines of a reference marked in the middle.
- Unlike the web: a file is laid out whole at once, so there is no guard; lines picked in it are marked in the place of those opened; a file on disk is read again when lines of it are opened, as an answer can name what was just written; and when it changes, the place and the mark move with its lines.

Limits:

- A file of 1 MB whose lines all wrap takes 15–30 ms to lay out, when it is opened and at each change of width.

### R4 — Pull requests (done)
- Tabs with their state and a close button, the header with Refresh and Outdated, the description, the diff between the pinned commits, polling.
- Unlike the web: a tab that is shown stays in sight when the strip has less room, and a description takes the place of the one before once it has its height, without moving the files.

What it leaves out: references in a description are text, as on the web.

### R5 — Composer and transcript (done)
- References in the composer; references and links to pull requests that open from answers and user messages; the pull requests that a sent message names; lines picked in the transcript's diffs; the files card, `/diff` and Review changes in the session menu.
- Unlike the web: a reference in the composer is one unit, which the caret doesn't go into, and one longer than a row loses its start. In a narrow window a sent message opens its pull requests and leaves the pane as it is: opened, it would hide the conversation. A message that names more than ten opens none, as a pasted backtrace or changelog names dozens. A link to a pull request whose text names something else shows the number that it opens. Outside a repository `/diff` toggles Files, which stands for Changes there.

Limits:

- After 100 references in the composer's text the others stay plain text, as the input lays out all of its units at every key. So do those after which their places in the text add up to 2 MB, as the input reads the text from its start for each: some 40 in a text of 200 KB.

### R6 — Together (done)
- `src/app/tests/review/flows.rs`: from an answer to a file or a pull request, from there into a message, and from that back; a restart, two conversations, a run, a narrow window, a conversation that is closed.

## Phase 4 — navigation (done)

The sidebar, keyboard, palette, tree, worktrees and deletion of `docs/design/05-desktop.md`, `10-keyboard.md`, `06-worktrees.md` and `12-worktree-tabs.md`, which takes precedence over `08-delete-sessions.md`. N1 comes first and alone; N2–N5 are independent of each other; N6 joins them.

Decided for the whole phase:

- What the web has and this client doesn't: the status filters, as Needs you and Active show the same; the page of a folder without a conversation (`/folder`), whose place the start screen takes; the page of all sessions, whose place the palette takes; the base of a new worktree, which is always `origin/main`, else `origin/master`; instructions for the summary of a branch; labels in the tree; one-line rows.
- × deletes a conversation, and always asks. Close stays in the session menu: it stops pi and keeps the session, which the web can't.
- ⌘K [ and ] step through the running conversations of the folder, so that they never start pi. A click on a checkout's label, or its folder in the palette, opens the latest conversation there, which resumes it when it is closed, or starts one where there is none.
- The palette is the only search.
- What a dialog is about is a session file, an agent id or a worktree's path, taken when it is asked for, with the title it had. It never goes by the place of a row. What is confirmed is what the dialog named, whatever the list became since; when that is gone, nothing else is taken in its place.
- Names of folders, branches, sessions and what git answers are anyone's text: on a line they go through `visible.rs`.
- The sidebar renders for `OverviewChanged` and for another open conversation, never for a streamed word, and nothing in it moves on its own.

### N1 — Foundation (done)
- `SidebarView` in the baseline, the `sidebar` frame, all of `RepoLayout`; `PATCH /api/sidebar`, `POST` and `DELETE /api/worktrees`, `DELETE /api/sessions`, `POST /api/agents/:id/tree/navigate`.
- `overview.rs`, `store/{navigation,sidebar}.rs`, `commands.rs`, `keymap.rs`, and the repositories and sessions of the harness.
- Opening a conversation opens its groups, once: they can be collapsed over it after that.
- A new conversation opens its review, as on the web, in a window with room for both: one started in a folder, from the picker or the menu, or in a new worktree. One that is resumed, restarted or reopened doesn't.

### N2 — Sidebar (done)
- Needs you, Active and the groups with their labels: collapse, pin, New conversation, New worktree, Remove worktree; the strip with the numbered conversations; the footer with the connection, the help, the settings and the toggle.
- Unlike the web: only the rows in sight are drawn, however many there are, and Tab scrolls to the next one.

### N3 — Keyboard and palette (done)
- ⌘K and then P, C, [, ], 1–9, B, S or H; ⌘P, ⌘1–9 and ⌘B at once; the pill, which also says why a key did nothing; the help; the palette.
- Shortcuts work over what an extension asks in the dock, and don't answer it. Over a dialog, a popover or a menu only the help opens.
- Unlike the web: ⌘K [ and ] go around the running conversations only, and the palette has Open file, which opens the pane on the search of Files, with nothing typed. It needs an open conversation, whose folder is searched.

Limits:

- A held Enter breaks one line in the dialogs' texts of several lines; ⇧Enter goes on.
- With an input method, a key pressed before the pill is drawn, a frame after ⌘K, can still go to the method.
- The pill lies over the composer's Send button while it shows.
- The palette finds titles and names of folders, not paths or what was said.

### N4 — Tree (done)
- The Tree tab, `/tree` and Session tree in the menu; Go here, with a summary of the branch that is left if asked for; Fork from here; branches that collapse; the arrow keys. A fork leaves the user where they went meanwhile, with its text in the draft of the conversation forked.
- The dialog of Go here is about the entry, the agent and its session, and closes when another is on screen. It waits until the stream has the branch, 1.5 s at most.
- The tree is made anew when something is committed or the session goes elsewhere, not for a streamed word. What is in sight stays there.

Limits:

- During a run a line over the rows says that they are off, and moves them down by its height.
- With Tree there is one tab more, so the strip of tabs scrolls sooner beside the conversation.
- Which branches are collapsed is forgotten with the app.

### N5 — Worktrees and deletion (done)
- The dialogs that make a worktree, remove one and delete a conversation, "Conversation closed" with Reopen, the project picker by repository.
- A worktree with changes is asked about a second time and only then removed by force. One is removed at a time, and none is made with its name meanwhile.
- Unlike the web: a question can't be confirmed while keys are pressed and for 0.6 s after, and Enter confirms it only on the button.

### N6 — Together (done)
- `src/app/tests/navigation.rs`: what is confirmed after the list moved, one dialog over another, the focus after each, Escape, a narrow window, names that pose as others, and what a streamed word draws.

## Later phases

5. Finish: outline, signed `.app`.
