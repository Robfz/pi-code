# Plan — native desktop client

`packages/desktop`: a gpui (Rust) client for macOS with everything the web client does on desktop. The web client stays, for the phone and the browser.

Why native: streaming the same conversation takes 9–17% of a core against 40–47% for the web client in its own Edge, and 66–94 MB settled against 89–112 MB for the page alone.

Out of scope: phone screens, share target, service worker, web push. Notifications come from `agent` frames, so they only arrive while the app runs.

## Architecture

- `protocol.rs`, `live.rs`, `session.rs`: port of `packages/protocol`. The server and every client must reduce events identically; `tests/oracle.rs` runs the TypeScript reducers and compares every step. A change to `live.ts` or `caches.ts` needs the same change here.
- `api.rs`: one method per route (`web/src/lib/api.ts`). Each request runs on its own thread and returns a future to await in `cx.spawn`. Non-GET requests need `Origin` (the server's own URL) and `Content-Type: application/json`, even without a body.
- `client.rs`: snapshots and the SSE stream, on threads, decoded there, one channel to the UI.
- `rows.rs`: transcript → list rows. A block keeps its key from streaming to committed, so its view and height survive the commit.
- `store.rs`: the `Store` entity: agents, sessions, branches, connection, open conversation, and acks. Views hold it, observe it, and send commands through `store.api`.
- `drafts.rs`: the `Drafts` entity (`store.drafts`): composer text, selection and attachments per conversation. Whatever else puts text in the composer goes through it (`replace`). Apart from the store, so typing re-renders nothing else; the transcript is a cached view for the same reason.
- `user_message.rs`, `slash.rs`, `attachments.rs`: what a prompt is made of. `views/composer/`: the composer, its completions and the client's own slash commands.
- `conversation.rs`: the open conversation's session, rows and list. The list is told exactly which rows changed; never reset it on an event.
- `session_actions.rs`: what the session menu, its dialogs and the model picker do to a session, with errors as notifications. A fork's text reaches the composer as the store's `ReplaceDraft` event.
- `views/`: `sidebar`, `header`, `transcript`, `dock` (the panels under the transcript, over the `status` line), each an entity. `app.rs` only composes them.
- `overview.rs`: the sidebar's rows, their order, titles and statuses, without UI. `views/session_list.rs` lists them and opens and closes conversations; `views/project_picker.rs` starts them.
- `notifications.rs`: which change notifies, its wording and the badge's count, without UI. `notifier.rs` applies it; `macos.rs` has what gpui lacks.
- Look: the web client's layout and colours with gpui-kit's controls.

## Working on it

- `cargo test`, `cargo clippy --all-targets`, `cargo fmt` in `packages/desktop`; Rust comes from mise. Build with `--release`.
- Test against the e2e harness (fake pi), never the real server: it has live sessions. `node dev/harness.ts [<fixture>[@<speed>] …]` starts one with a conversation per fixture and prints its URL and agent ids; `tests/harness/mod.rs` does it from Rust, for `tests/api.rs` and `src/app/tests.rs` (the window, headless). Don't run `e2e/global-setup.ts` for this: it rebuilds `packages/web/dist`.
- UI checks: build with `--features gpui-kit/driver,gpui-kit/driver-in-release` into another `CARGO_TARGET_DIR`, run with `GPUI_KIT_DRIVER=stdin`, and send `click 150 50`, `scroll 750 500 0 900`, `screenshot /tmp/x.png`, `quit`. Look at the screenshots.
- Notifications need a bundle: `dev/bundle.sh` makes `target/Pi Code.app`. The plain binary, or an app under `/tmp`, runs without them. The Dock badge works in the plain binary; in the app it needs the notification permission, asked for at the first notification.
- `--data-dir <folder>` moves what the app writes (drafts); always pass it with a test server. Nothing is written in tests, which don't set `DataDir`.
- gpui-kit is pinned at 1.1.0; its source is in `~/.cargo/registry/src`.

## Phase 1 — usable daily

In order. D1 and D2 come first and alone; D3–D6 are independent of each other.

### D1 — Module split and commands (done)
- `app.rs` into a store (agents, sessions, open conversation), sidebar, transcript and status views.
- `api.rs`: `rpc`, `ack`, `ui-responses`, `trust`, `restart`, open and close agent, with the contract's error codes (`web/src/lib/api.ts`).
- Ack the conversation on screen as `LiveRegistry.show`, `ack` and `resume` do.
- Done when: each command is tested against the harness, including an error response.

### D2 — Composer (done)
- Send, steer, follow-up, abort; queue display; drafts per conversation; history; `set_editor_text`.
- Paste, drop and attach images, with the web's resize limits. Slash commands and `@file` completion.
- Source: `web/src/features/conversation/composer*.tsx`, `slash-commands.ts`, `queue-display.tsx`, `store/drafts.ts`.
- Left for the task that brings what it needs: `/resume` (D5); `/session`, `/fork` and `/name`, `/model`, `/thinking` without an argument (D4); `/tree`, `/diff`, colored and whole-deleted references, and opening the PRs a message names (phases 3 and 4).
- Done when: a prompt, a steer, an abort and an image go through the harness, and a failed send keeps the draft.

### D3 — Dialogs and agent state (done)
- `select`, `confirm`, `input`, `editor` with countdowns; trust prompt; exited agent with stderr and restart; notices, widgets, statuses.
- Source: `features/conversation/dialogs/`, `agent-state.tsx`, `extension-ui.tsx`.
- Done when: the `extension-dialog` fixture can be answered, and an expired dialog goes away.

### D4 — Model and thinking pickers, session menu (done)
- Source: `model-picker.tsx`, `session-menu-items.ts`, `session-actions.ts`, `context-meter.tsx`.

### D5 — New and past sessions (done)
- Session list with search, project picker, new conversation, resume, close.
- Source: `features/catalog/`.

### D6 — Notifications (done)
- Native notification and Dock badge on finished, failed and input, not for the conversation in front; clicking opens it.

Then one review of the whole phase, and a PR.

## Later phases

2. Transcript: turns and grouping, every tool view in `web/src/tools`, images, file references, cost and context.
3. Review: diffs, file viewer, PR tabs, line comments into the composer.
4. Navigation: sidebar groups, pins and filters, palette, keyboard (`docs/design/10-keyboard.md`), `/tree`, worktrees, delete.
5. Finish: themes, settings, outline, signed `.app` with an icon.
