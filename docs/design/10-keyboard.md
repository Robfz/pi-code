# Keyboard shortcuts

pi-code's keyboard layer: shared shortcut infrastructure, switching between live conversations, starting a new one, starting a PR review, toggling the sidebar, a help screen and a command palette ("Search or jump") that finds conversations and folders and runs the same commands. Decisions and rationale: [`../../maps/2026-11-05-keyboard.md`](../../maps/2026-11-05-keyboard.md). Where this document overlaps `03-web-client.md` or `05-desktop.md`, it takes precedence.

Every shortcut is a tmux-style **leader**: ⌘K, then one plain key. ⌘B also toggles the sidebar directly everywhere, and the installed Chrome app window takes ⌘1–9 directly. The palette also opens directly on ⌘P in the app window and ⇧⌘P in a browser tab, which keeps ⌘P for printing. Key handling isn't gated by viewport or pointer: shortcuts work at every size and simply can't fire without a hardware keyboard (F3, F4).

## Platforms and contexts

| Platform | Detected by | Modifier | Leader | Labels |
|---|---|---|---|---|
| macOS, iPadOS | `navigator.userAgent` matches `Macintosh`, `iPhone` or `iPad` (iPadOS Safari reports a Mac, F15; `packages/web/src/sw.ts` tests `Macintosh` the same way) | `metaKey` | ⌘K | ⌘ |
| Windows, Linux | otherwise | `ctrlKey` | Ctrl+K | Ctrl |

The help screen, the pending indicator and the notices show the platform's label; below, ⌘ stands for either.

| Context | Detected by | Bindings |
|---|---|---|
| App | `(display-mode: standalone), (display-mode: window-controls-overlay)` matches. With the title bar hidden, the manifest's `display_override` puts the installed Chrome app in `window-controls-overlay`, where `standalone` alone doesn't match | Leader, ⌘B and the palette on ⌘P, plus ⌘1–9 directly, except under Safari rules |
| Tab | otherwise | Leader, ⌘B and the palette on ⇧⌘P; the browser keeps ⌘P for printing and ⌘1–9 for its tabs |

**Safari rules** (no direct digits; the help screen's digit note) apply when the user agent contains `AppleWebKit/` and not `Chrome/`: Safari, whose Dock and Home Screen web apps are the app context (F15) but never receive ⌘1–9 (F16, F17), and every iPadOS browser, since Chrome, Edge and Firefox there (`CriOS/`, `EdgiOS/`, `FxiOS/`) run on WebKit and are as untested (F14). Every Chromium-engine browser sends `Chrome/`. The check skips `Safari/` and `Version/`: Chrome sends `Safari/` too, and WebKit web views may omit both.

Browsers in scope: Chrome and Safari, on macOS and iPadOS, plus Chrome on Windows and Linux.

## Keymap

| Command (`commands.ts`) | Title | Section | After the leader | Direct |
|---|---|---|---|---|
| `palette.toggle` | Search or jump | Conversations | P | ⌘P in the app context, ⇧⌘P in a tab |
| `conversation.new` | New conversation | Conversations | C | — |
| `conversation.previous` | Previous conversation | Conversations | [ | — |
| `conversation.next` | Next conversation | Conversations | ] | — |
| `conversation.goTo` | Go to conversation 1–9 | Conversations | 1–9 | ⌘1–9, Chrome app window only |
| `sidebar.toggle` | Toggle sidebar | View | B | ⌘B, in every context |
| `help.toggle` | Keyboard shortcuts | Help | H | — |

- The key after the leader counts with or without ⌘ held, and is swallowed: ⌘K ⌘C doesn't copy.
- ⌘K isn't in Chrome's reserved list (F5), so the page receives it first in tabs and app windows. Whether Safari delivers it is untested. Chrome binds Ctrl+K and Ctrl+1–9 on Windows but reserves neither.
- ⌘B isn't in Chrome's reserved list either (F5), so the page receives it in tabs and app windows.
- A tab leaves ⌘P alone: only ⇧⌘P opens the palette there, so printing keeps its key.
- The composer's `/hotkeys` stays TUI-only ("Use the TUI for this", `03-web-client.md`): it lists pi's TUI keybindings, which don't apply in the browser (F2).

## Leader

A pending flag in the keyboard provider, with no timeout: the indicator and Esc cover a forgotten leader, as in tmux and VS Code.

| State | Event | Effect |
|---|---|---|
| Idle | ⌘K | Swallowed (`preventDefault`, `stopPropagation`); pending; the indicator shows |
| Idle | a direct key: ⌘B, the palette's (⌘P app, ⇧⌘P tab), or ⌘1–9 in the app context outside Safari rules | Swallowed; its command runs (but see [When shortcuts are off](#when-shortcuts-are-off)) |
| Pending | Esc | Swallowed, so it doesn't also dismiss the composer's slash menu or an open dialog; idle; an open palette closes |
| Pending | a bound key, with or without ⌘ | Swallowed; idle; the command runs (but see [When shortcuts are off](#when-shortcuts-are-off)) |
| Pending | an unbound key | Swallowed; idle; the notice reads "⌘K X: not a command" |
| Pending | a bare modifier keydown (`Meta`, `Control`, `Shift`, `Alt`) | Ignored; still pending |
| Pending | a repeat of ⌘K (`event.repeat`) | Swallowed, so a held Ctrl+K doesn't reach Chrome's address-bar search; still pending |
| Idle, after a second key | repeats of that key (`event.repeat`, same `code`) | Swallowed, so a held ⌘K [ doesn't type into the composer and a held ⌘K ⌘P doesn't reach a tab's print |
| Pending | window `blur` | Idle |
| Pending | a keydown with `isComposing` or `keyCode === 229` | Not swallowed (the IME keeps it); idle |

**Indicator and notices** share one pill, `role="status"`, fixed at the bottom-right corner (inset by the safe area), `pointer-events-none`, above dialogs, styled as a popover (`--popover`, `--input` hairline). It has three states: pending ("⌘K … Esc to cancel"), the unbound-key notice and the [off-state](#when-shortcuts-are-off) notice, each notice for 1.5 s. It renders through a portal into `document.body` that mounts only while the pill shows, so it is created after a modal's `hideOthers` and isn't `aria-hidden` while a dialog is open. Not a Sonner toast, which would stack per keystroke; bottom-center holds the composer. Keys render as `<kbd>`, styled like the `esc` hint in `packages/web/src/features/conversation/model-picker.tsx`.

## Matching

- **Modifiers.** The leader and direct keys need the platform modifier and no other: no Shift, no Alt (Windows reports AltGr as Ctrl+Alt, so AltGr+J isn't the leader), and on macOS no Ctrl. A direct binding marked `shift` (the tab's ⇧⌘P) needs Shift held as well, and doesn't take the key without it. The second key may carry only the platform modifier; with Shift or Alt it's unbound.
- **Digits** match by `code` (`Digit1`–`Digit9`): AZERTY's digit row types `&é"…`.
- **Letters** (K, C, P, B, H) match by `key`, lower-cased, so they follow the user's layout. When `key` isn't a Latin letter (Cyrillic, Greek), they fall back to `code` (`KeyC` → c).
- **Brackets** match by `code` (`BracketLeft` → [, `BracketRight` → ]), whatever the layout types there: German has Ü and + on those keys and types [ and ] with AltGr, which a second key can't carry. Help, the pill and the palette label them [ and ].
- **Repeats.** A held direct key acts once; its auto-repeats are swallowed, so a held ⌘P doesn't toggle the palette on and off.
- **IME.** Keydowns with `isComposing` set or `keyCode === 229` are never handled, and cancel a pending leader; the second check catches Safari's composition-commit key, which arrives without `isComposing`. The composer already ignores `isComposing` keydowns (`packages/web/src/features/conversation/composer.tsx`).

## When shortcuts are off

While a modal, sheet, popover or menu is open, the leader still arms but the only live second keys are H (`help.toggle`), so the help screen closes with the key that opened it, and P (`palette.toggle`) while the palette is the one open overlay, which closes it. Help opens over dialogs, sheets and menus; an open popover (the model picker, `packages/web/src/features/review/branch-picker.tsx`) closes as focus moves into help. Another bound key shows the notice "⌘K C is off while a dialog is open"; direct keys (⌘1–9, ⌘B, the palette's) aren't intercepted, except the palette's while the palette is the one open overlay, which closes it. The app window's ⌘P is kept from printing even when it doesn't open the palette. This stops ⌘2 from navigating away under an open picker, and the palette from opening over another dialog.

"Open" is checked on each keydown in the DOM: an element matching `[role="dialog"][data-state="open"]` or `[role="menu"][data-state="open"]`. Radix sets these on every `DialogContent`, `SheetContent` (modal or not), `PopoverContent` and `DropdownMenuContent` (`packages/web/src/components/ui/`), so no overlay registers itself. That includes the non-modal conversation sheets `DialogHost` (`packages/web/src/features/conversation/dialogs/dialog-host.tsx`) and `TrustSheet` (`packages/web/src/features/conversation/agent-state.tsx`), though the sidebar stays usable beside them (F13). The composer's slash menu is a `role="listbox"`, so it doesn't turn shortcuts off.

## Infrastructure

`packages/web/src/features/keyboard/`:

| File | Holds |
|---|---|
| `commands.ts` | The static command list `{ id, title, section }` (the Keymap table), read by the help screen and the palette |
| `keymap.ts` | Bindings: leader keys and direct ⌘B to command ids everywhere, the palette's ⌘P (app) or ⇧⌘P (tab), plus the direct digits in the app context outside Safari rules. Context, platform and Safari detection; key and code matching; key labels (`chordLabel`, `shortcutsFor`) |
| `keyboard-provider.tsx` | `KeyboardProvider`: the handler registry, the leader state, the window listeners, the pill, the help dialog and the palette's open state (`usePalette`). `useCommand(id, handler)` registers a handler for the component's lifetime; `conversation.goTo`'s handler takes the position (1–9). `useKeyboard()` gives `register`, `run(id)`, which the palette runs commands through, and `openHelp` / `openPalette`; `usePalette()` gives the palette's `open` / `setOpen` and `registered`, the set of commands with a handler, which it lists. `CommandKeys` renders a command's keys in the current context, `commandKeysLabel` gives them as text |
| `shell-commands.tsx` | `ShellCommands`: registers `conversation.new`, `.previous`, `.next` and `.goTo`, and hosts the `ProjectPicker` that `conversation.new` opens |

`AppShell` (`packages/web/src/features/pwa/app-shell.tsx`) renders `KeyboardProvider`, with `ShellCommands`, `CommandPalette` and, on desktop, `SidebarCommand` inside it, inside `WorktreeActionsProvider` and `DeleteConversationProvider`, around the layout: the picker's `NewWorktreeButton` on repo groups calls `useWorktreeActions()`, which throws outside its provider (`packages/web/src/features/worktrees/worktree-actions.tsx`). The provider mounts one `keydown` listener on `window` in the capture phase, which runs before Radix's document-level Escape listener and React's root listener, so swallowing a key keeps it from the composer, the slash menu and open dialogs. A key bound to a command with no registered handler behaves as unbound. The conversation commands register from `AppShell`, not from `Sidebar`: `AppShell` swaps `<Sidebar>` for the strip when it's collapsed, and phone sizes mount neither (F12).

## Toggle sidebar

⌘K B and ⌘B collapse the sidebar to its strip and expand it again, as its toggle button does, and `aria-expanded` on the toggle follows. `AppShell` holds the state, which only the user changes ([`05-desktop.md`](05-desktop.md), "Layout"), so it registers `sidebar.toggle` through `SidebarCommand`, a child of `KeyboardProvider` it renders only where the docked sidebar exists (`DESKTOP_QUERY`). Below that the command isn't registered: ⌘K B shows "not a command" and ⌘B goes to the browser; phones have no sidebar.

The shortcut leaves focus where it is, unless focus is inside `<aside id="app-sidebar">`, whose contents (the sidebar or the strip) swap on every toggle and would drop focus to the body: then the new toggle button takes focus, as after a click.

## Switch conversation

`ShellCommands` computes the lists when a command runs, from the same groups the sidebar shows (`overviewGroups(live)`, `packages/web/src/features/sidebar/sidebar-model.ts`), ignoring the sidebar's filters. The current conversation is the route's `agentId` (`useParams({ strict: false })`), on the conversation, tree and diff routes alike.

- **⌘K ] / ⌘K [** step to the next or previous conversation of the current folder (the route's agent's cwd, or `/folder`'s) in the sidebar's order: `folderOf(groups, folder).rows`, the latest-active first ([`05-desktop.md`](05-desktop.md), "Ordering"), without those that don't open (`rowOpenable`: a session or exited agent in a missing folder), wrapping at both ends. From `/folder` ] opens the first and [ the last, as if stepping in from beyond the ends. Opening a row is selecting it in the sidebar (`useOpenConversation`): a live agent navigates, an exited one restarts and a past session resumes, spawning pi; while one opens, further steps do nothing. Without a current folder (`/`, Settings, `/sessions`, a closed conversation) they do nothing.
- **⌘K 1–9** (and ⌘1–9 in the Chrome app window) open the live conversation at that position: `activeRows(groups)[n − 1]`, live agents (`isLive`) in `compareRecency` order (`packages/protocol/src/recency.ts`; F8), the numbers of the collapsed strip, whether the sidebar is open or collapsed. Positions are live, so these never restart or resume. An empty position does nothing.

## New conversation

⌘K C opens the project picker (`ProjectPicker`, `packages/web/src/features/catalog/project-picker.tsx`) hosted by `ShellCommands`, the same picker as the sidebar's and the strip's New conversation buttons, on every route and with the sidebar closed. It opens in place: Esc leaves the user where they were, which navigating to the manifest shortcut's `/?new=1` (`useNewConversationPicker`) would not, since that lands on `/`. Choosing a project opens the agent and navigates to it (`useOpenAgent`).

## Command palette

`CommandPalette` (`packages/web/src/features/palette/command-palette.tsx`), a cmdk `CommandDialog` titled "Search or jump", mounted by `AppShell` under `KeyboardProvider` on every route and size. `palette.toggle` (⌘K P, and directly ⌘P in the app context, ⇧⌘P in a tab) opens and closes it, and the sidebar's Search button opens it; phones have no button but take the keys. Esc always closes it: with a query, with no results, with an item highlighted, and while a leader is pending (the provider swallows that Esc and closes the palette itself, unless another overlay is open over it). Each open starts with an empty query, reset on opening since the dialog keeps its content mounted through the exit animation.

- **Contents**, one list in three groups, each item doing what its sidebar row or key does, the palette closing first:
  - **Conversations**: every row of the overview (`overviewGroups`), each with its `StatusDot`, title, meta (`RowMeta`: "Waiting for you" or "Failed", else the branch or checkout, then its folder's label, `repo/checkout` for a checkout's, the text the folder part of a query matches) and relative time. Selecting opens it by kind (`useOpenConversation`: a live agent navigates, an exited one restarts, a session resumes); rows that don't open (`rowOpenable`) are disabled, and every row while a folder's request runs, as in the sidebar.
  - **Folders**: plain folders and repos' checkouts (`groupFolders`, without a repo's container), each with its `ListingGroupIcon` and label (`repo/checkout` for a checkout) and a missing mark. Selecting one is selecting it in the sidebar (`useSelectFolder`); they're disabled while a folder's request runs.
  - **Commands**: `commands.ts`'s commands but `palette.toggle` and `conversation.goTo` (whose position is the key pressed), and only those with a registered handler (so not Toggle sidebar below `DESKTOP_QUERY`), each with its keys (`CommandKeys`: the direct chord where there is one, else the leader keys). Selecting one runs its handler (`run(id)`), as its key would.
- **Empty query**: the 8 most recent conversations (`recency.at`), then the commands; no folders.
- **Matching** (`palette-model.ts`, its own filtering: `shouldFilter={false}`): case-insensitive substrings, every whitespace-separated term in one of the item's texts: a conversation's title or folder label, a folder's label, a command's title. Conversations matching on their title alone come before those that need their folder label, each part the most recent first; at most 50 conversations and 20 folders. The lower-cased index (`paletteIndex`) is built once per overview and reused across opens, not per keystroke. Transcripts and paths aren't searched.

## Help screen

A dialog (`packages/web/src/components/ui/dialog.tsx`) titled "Keyboard shortcuts", opened by ⌘K H or the entry point, closed by ⌘K H, Esc or its ×.

- **Contents** are generated from `commands.ts` and the current context's bindings in `keymap.ts`: one table per section (Conversations, View, Help), each row the command's title and its keys in the platform's labels ("⌘K 1–9", plus "⌘1–9" in the Chrome app window; "⌘K B ⌘B"; "⌘K P ⌘P", or "⌘K P ⇧⌘P" in a tab; "⌘K ["). A line above the tables says the leader is ⌘K followed by a key, with or without ⌘, and that Esc cancels. Under Safari rules, a note says to press the digit without ⌘.
- **Entry point:** a quiet round button (`KeyboardIcon`, `aria-label` and `title` "Keyboard shortcuts") rendered by `AppShell` in the sidebar's footer, before the Toggle sidebar button (`Sidebar`'s `actions`). It exists only in the expanded sidebar (`DESKTOP_QUERY`, 64rem, `packages/web/src/lib/use-media-query.ts`), so it is hidden at phone sizes, on portrait iPads and while the sidebar is collapsed to its strip; ⌘K H still opens the help there. Its title carries no keys: v1 has no tooltip or menu hints.

## Tests

- `keymap.ts`: key and code matching across QWERTY, AZERTY, Dvorak, Cyrillic and German events, brackets by code; modifiers including AltGr and the Shift chord; platform and Safari-rules detection over user-agent fixtures (macOS Safari, Chrome, Edge, iPad `CriOS/`); context from `matchMedia`; direct ⌘B in every context; the palette's ⌘K P, ⌘P (app) and ⇧⌘P (tab), and no plain ⌘P in a tab; ⌘K [ and ⌘K ]; chord labels with Shift.
- Provider: pending, Esc, blur, bound and unbound keys with and without ⌘, bare modifiers and repeats, IME `isComposing` and 229, direct digits, ⌘B and the palette's key per context, the off state with each overlay kind, the help exception, the palette not opening over another dialog, ⌘K P opening and closing it, and a pending leader's Esc closing it, ⌘K N unbound, the slash menu left alone; the pill's three states, and the pill not `aria-hidden` over a modal dialog.
- Palette: `palette-model.ts`'s index, matching, ranking, caps and empty query; the palette opening on its key and from the sidebar's Search button, ⌘K P opening and closing it, its groups for an empty query and a typed one, selecting a conversation (navigating, resuming), a folder and a command (help, the project picker), each closing it, Esc with a query, with no results and over a pending leader, its key closing it, and phones listing only registered commands.
- `ShellCommands`: positions with the sidebar open and collapsed, empty positions; stepping through the current folder in the sidebar's order (wrapping, skipping what doesn't open, restarting and resuming, waiting while one opens, from `/folder`, nothing without a folder); the picker with the sidebar closed, and the picker listing a repo project.
- `AppShell`: ⌘K B and ⌘B collapse and expand the sidebar with `aria-expanded` following; focus left alone outside the sidebar and moved to the toggle from inside it; no handler below `DESKTOP_QUERY`.
- Help screen per context and platform; the entry point's absence below `DESKTOP_QUERY`.

## Limitations

- In Safari, the digit after ⌘K must be pressed without ⌘; with ⌘ held, Safari switches tabs and the page never sees the key (F16, F17).
- A 10th live agent and later have no position key; previous/next still reach those in the current folder.
- Positions follow prompts: sending a prompt moves that agent to 1 and renumbers the rest (F8), and a conversation started with ⌘K C stays below every prompted one until its first prompt. Positions are shown only by the collapsed strip's numbers.
- On Windows and Linux, which keys Chrome keeps for itself comes from Chromium's source (F5); only macOS was tested by hand (F16, F17).
- Whether ⌘B reaches the page in Safari is unverified by hand; ⌘K B works wherever the leader does.
- Firefox reserves ⇧⌘P (Ctrl+Shift+P on Windows and Linux) for a private window and never passes it to the page, so in a Firefox tab the palette opens on ⌘K P and from the sidebar's Search button, though help and the button's title show ⇧⌘P too.
- Below `DESKTOP_QUERY` there is no sidebar and `sidebar.toggle` isn't registered, so ⌘K B shows "not a command" and ⌘B goes to the browser.
- The leader costs two keystrokes per action, by design: no single modifier family is free of system, browser and layout clashes (F9).

### Open question: iPad

Whether ⌘K and ⌘1–9 reach the page in iPad Safari and in iPad Home Screen apps is untested (F14); a manual keydown test with a hardware keyboard is pending, and Chrome, Edge and Firefox on iPadOS share WebKit and the same unknown. Until then every iPadOS browser gets Safari rules: the leader with a plain digit, no direct digits. If ⌘K doesn't reach the page there, no shortcut works on iPad, and the help entry point on a landscape iPad (≥64rem) lists keys that do nothing. Holding ⌘ on iPad shows the system shortcut overlay, which pages can't add to (F15).
