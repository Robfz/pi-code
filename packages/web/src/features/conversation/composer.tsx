import {
  formatFileBlock,
  type ImageContent,
  prRefNumbers,
  RPC_BODY_LIMIT,
  type RpcCommandBody,
} from "@pi-code/protocol";
import { useQuery } from "@tanstack/react-query";
import { ArrowUpIcon, FileTextIcon, PlusIcon, XIcon } from "lucide-react";
import {
  type ClipboardEvent,
  type KeyboardEvent,
  type ReactNode,
  type SyntheticEvent,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from "react";
import { toast } from "sonner";
import { StopGlyph } from "@/components/stop-glyph";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { useOpenSentPrs } from "@/features/review/open-reference";
import { errorMessage, rpc } from "@/lib/api";
import { imageSrc } from "@/lib/content";
import { queryKeys } from "@/lib/query-client";
import { cn } from "@/lib/utils";
import { useConversation, useConversationStore } from "@/store/context";
import type { ConversationStore } from "@/store/conversation-store";
import { caretAt, type DraftSelection, EMPTY_DRAFT, useDrafts } from "@/store/drafts";
import { selectEditorText, selectIsRunning, selectPromptHistory } from "@/store/selectors";
import { type Attachment, composePromptMessage } from "./attachments";
import { ComposerInput, selectionOf } from "./composer-input";
import { ModelPicker } from "./model-picker";
import {
  BUILTIN_COMMANDS,
  commandItems,
  filterSlashItems,
  findBuiltin,
  parseBash,
  parseSlash,
  type SlashItem,
  SOURCE_LABEL,
  slashQuery,
  splitSkillCommand,
} from "./slash-commands";
import { useAttachFiles } from "./use-attach-files";
import { useBuiltinCommands } from "./use-builtin-commands";
import { useStopRun } from "./use-stop-run";

/** Phones and tablets: Enter inserts a newline, sending is a button tap. */
function isCoarsePointer(): boolean {
  return typeof window !== "undefined" && window.matchMedia?.("(pointer: coarse)").matches === true;
}

/** The composer's round buttons: `--btn` across, a 20px icon. */
const ROUND =
  "size-(--btn) shrink-0 rounded-full disabled:opacity-100 [&_svg:not([class*='size-'])]:size-(--ic-btn)";

/** Quiet: a tint with a muted icon. */
const QUIET = "bg-chip text-muted-foreground hover:bg-accent hover:text-foreground";

/**
 * Send and Steer: quiet until there's something to send, then the accent ("you can act now").
 * `data-tone` says which.
 */
const TONE: Record<"quiet" | "accent", string> = {
  quiet: QUIET,
  accent: "bg-brand text-brand-foreground hover:bg-brand/90",
};

/**
 * The composer's shells: the card, and the phone's resting pill, one row of attach, a one-line
 * textarea and the send slot, without the model chip or attachments. Both keep the same textarea,
 * so switching keeps focus and the caret.
 */
export type ComposerVariant = "card" | "pill";

const SHELL: Record<ComposerVariant, string> = {
  card: "rounded-(--composer-radius) focus-within:shadow-[var(--float-shadow),0_0_0_1.5px_var(--brand-soft)]",
  pill: "flex items-center gap-2 rounded-full p-(--composer-pad)",
};

/** A shell's surface and shape; the inbox's stand-in for the pill takes the pill's. */
export function composerShellClass(variant: ComposerVariant): string {
  return cn("bg-popover shadow-float", SHELL[variant]);
}

/** The quiet round button (attach, Send with nothing to send), as the inbox's stand-in draws it. */
export const QUIET_ROUND = cn(ROUND, QUIET);

const MB = 1024 * 1024;

/** Last `set_editor_text` nonce applied per conversation store (outlives remounts). */
const seenEditorNonce = new WeakMap<ConversationStore, number>();
/** Last draft `external` applied per conversation store (outlives remounts). */
const seenExternal = new WeakMap<ConversationStore, number>();

/** Slash-command suggestions above the composer. */
function SlashMenu({
  id,
  items,
  active,
  onPick,
  onHover,
}: {
  id: string;
  items: SlashItem[];
  active: number;
  onPick(item: SlashItem): void;
  onHover(index: number): void;
}) {
  const listRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    listRef.current
      ?.querySelector(`[data-index="${active}"]`)
      ?.scrollIntoView?.({ block: "nearest" });
  }, [active]);
  return (
    <div
      ref={listRef}
      id={id}
      role="listbox"
      aria-label="Commands"
      className="absolute inset-x-0 bottom-full z-20 mb-2 flex max-h-64 flex-col overflow-y-auto rounded-16 bg-popover p-1 shadow-float"
    >
      {items.map((item, index) => (
        <button
          key={`${item.source}:${item.name}`}
          id={`${id}-${index}`}
          data-index={index}
          type="button"
          role="option"
          tabIndex={-1}
          aria-selected={index === active}
          // Keep focus in the textarea.
          onMouseDown={(event) => event.preventDefault()}
          onMouseEnter={() => onHover(index)}
          onClick={() => onPick(item)}
          className={cn(
            "flex min-w-0 cursor-pointer items-baseline gap-2 rounded-12 px-3 py-2 text-left text-sm",
            index === active && "bg-muted",
          )}
        >
          <span className="shrink-0 font-mono">/{item.name}</span>
          {item.argumentHint && (
            <span className="shrink-0 font-mono text-xs text-muted-foreground">
              {item.argumentHint}
            </span>
          )}
          <span className="min-w-0 flex-1 truncate text-xs text-muted-foreground">
            {item.description}
          </span>
          <Badge variant="outline" className="shrink-0 font-normal">
            {SOURCE_LABEL[item.source]}
          </Badge>
        </button>
      ))}
    </div>
  );
}

/**
 * Prompt composer (`docs/design/09-ui-overhaul.md`, "Composer"), in the `variant` shell: a raised,
 * floating card, or the phone's resting pill (`SHELL`).
 *
 * - Footer: attach and the model picker on the left (with `status`, between them the status in a
 *   box that keeps its width and takes the free room, pushing the model picker right, which
 *   truncates first); on the right Send (idle), or while running
 *   Stop with an empty draft and Queue and Steer once the draft has text or attachments (Stop
 *   leaves then, so it never sits beside a loud Steer). Send and Steer stay quiet until there's
 *   something to send. Stop & edit sits in `QueueDisplay`.
 * - Idle: Send → `prompt`.
 * - Running: Steer → `prompt { streamingBehavior: "steer" }`, Queue → `"followUp"`,
 *   Stop → `abort`.
 * - Desktop keys: Enter sends (steers while running), Alt+Enter queues, Shift+Enter newline,
 *   Escape stops a run.
 * - `/` autocompletes built-in and pi commands; built-ins run in the client.
 * - Up in an empty composer recalls the newest prompt of the active branch
 *   (`selectPromptHistory`), caret at its start, and with the caret at the start of a recalled
 *   prompt steps to the previous one. Down with the caret at the end recalls the next one, caret
 *   at its end, and past the newest empties the composer. A draft disables both, so it is never
 *   replaced. Edits to a recalled prompt are dropped on the next step. The slash menu takes the arrows first.
 * - `!cmd` → `bash`; `!!cmd` → `bash { excludeFromContext: true }`.
 * - Files come from Attach file, a paste into the textarea, or a drop on the conversation
 *   (`ConversationScreen`). Attached images go into `prompt.images` when the model accepts
 *   images, downscaled to 2048 px / re-encoded as JPEG when large (`prepareImage`). Other files
 *   are read as text (`readTextFile`) and prepended to the message as `<file>` blocks (pi's CLI
 *   convention). A prompt over the `/rpc` body limit isn't sent; the draft stays.
 * - Text, selection and attachments are the conversation's draft (`store/drafts.ts`), so they
 *   survive navigation. `set_editor_text` requests and Stop & edit replace the text; a draft
 *   changed outside the composer (fork, share, an inserted reference) focuses the textarea at
 *   the draft's selection, now or on the next mount.
 * - `ComposerInput` colors line and PR references blue and deletes line references whole.
 * - A sent message naming PRs (`#<number>`) opens their tabs once it's sent, the desktop pane on
 *   the last of them (`useOpenSentPrs`); the message goes to the agent as typed.
 * - `onSubmit` runs on every non-empty submit, before it is dispatched.
 */
export function Composer({
  onSubmit,
  variant = "card",
  status,
}: {
  onSubmit?: () => void;
  variant?: ComposerVariant;
  /** The card's status after the attach button (desktop's `ComposerStatus`), before the model chip. */
  status?: ReactNode;
} = {}) {
  const store = useConversationStore();
  const agentId = useConversation((s) => s.agentId);
  const hydrated = useConversation((s) => s.hydrated);
  const ready = useConversation((s) => s.hydrated && s.agent.status === "ready");
  const running = useConversation(selectIsRunning);
  const editorText = useConversation(selectEditorText);
  const history = useConversation(selectPromptHistory);
  const supportsImages = useConversation((s) => s.state?.model?.input.includes("image") === true);
  const attachFiles = useAttachFiles();
  const draft = useDrafts((s) => s.drafts[agentId] ?? EMPTY_DRAFT);
  const { text, attachments } = draft;
  const runBuiltin = useBuiltinCommands();
  const openSentPrs = useOpenSentPrs();
  const { stop, stopping } = useStopRun();
  const [menuIndex, setMenuIndex] = useState(0);
  const [menuDismissed, setMenuDismissed] = useState(false);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const fileRef = useRef<HTMLInputElement>(null);
  const menuId = useId();

  // Apply set_editor_text requests that arrive after the first snapshot (including while the
  // tree screen replaced this one, e.g. "Go here" on a user message); the one already in the
  // first snapshot is history, not a request for this screen.
  useEffect(() => {
    if (!hydrated) return;
    const nonce = editorText?.nonce ?? 0;
    const seen = seenEditorNonce.get(store);
    if (seen === undefined) {
      seenEditorNonce.set(store, nonce);
      return;
    }
    if (editorText && nonce !== seen) {
      seenEditorNonce.set(store, nonce);
      useDrafts.getState().replace(agentId, editorText.text);
    }
  }, [editorText, hydrated, store, agentId]);

  // Draft changes made outside the composer, while mounted or since the last mount.
  useEffect(() => {
    if ((seenExternal.get(store) ?? 0) === draft.external) return;
    seenExternal.set(store, draft.external);
    const el = textareaRef.current;
    if (!el) return;
    el.focus();
    el.setSelectionRange(draft.selection.start, draft.selection.end);
  }, [draft.external, draft.selection, store]);

  // Images can't be sent to a model without image input.
  useEffect(() => {
    if (supportsImages || !attachments.some((a) => a.kind === "image")) return;
    useDrafts.getState().setAttachments(
      agentId,
      attachments.filter((a) => a.kind !== "image"),
    );
  }, [supportsImages, attachments, agentId]);

  // Autosize where `field-sizing: content` is unsupported (Safari, Firefox); the pill's one line
  // has a fixed height.
  useEffect(() => {
    const el = textareaRef.current;
    if (!el || (typeof CSS !== "undefined" && CSS.supports?.("field-sizing", "content"))) return;
    void text;
    el.style.height = "auto";
    if (variant === "card") el.style.height = `${el.scrollHeight}px`;
    else el.style.height = "";
  }, [text, variant]);

  // Slash autocomplete.
  const query = slashQuery(text);
  const commands = useQuery({
    queryKey: queryKeys.commands(agentId),
    queryFn: () => rpc(agentId, { type: "get_commands" }),
    enabled: ready && query !== null,
    staleTime: 60_000,
  });
  const menuItems = useMemo(
    () =>
      query === null
        ? []
        : filterSlashItems(
            [...BUILTIN_COMMANDS, ...commandItems(commands.data?.commands ?? [])],
            query,
          ),
    [query, commands.data],
  );
  const menuOpen = ready && query !== null && !menuDismissed && menuItems.length > 0;
  const activeIndex = Math.min(menuIndex, Math.max(0, menuItems.length - 1));

  function setText(value: string) {
    useDrafts.getState().edit(agentId, value, caretAt(value.length));
  }

  function setAttachments(value: Attachment[]) {
    useDrafts.getState().setAttachments(agentId, value);
  }

  /** Puts back what a failed send took, unless the draft has been written to since. */
  function restore(message: string, taken: Attachment[] = []) {
    const current = useDrafts.getState().drafts[agentId] ?? EMPTY_DRAFT;
    if (current.text === "") setText(message);
    if (current.attachments.length === 0 && taken.length > 0) setAttachments(taken);
  }

  /** Typing and caret moves. */
  function onEdit(event: SyntheticEvent<HTMLTextAreaElement>) {
    const el = event.currentTarget;
    useDrafts.getState().edit(agentId, el.value, selectionOf(el));
  }

  function updateText(value: string, selection: DraftSelection) {
    useDrafts.getState().edit(agentId, value, selection);
    setMenuIndex(0);
    if (slashQuery(value) === null) setMenuDismissed(false);
  }

  const pill = variant === "pill";
  const hasDraft = text.trim() !== "" || attachments.length > 0;
  const canSend = ready && hasDraft;
  const sendTone = canSend ? "accent" : "quiet";

  async function runBash(message: string, command: string, excludeFromContext: boolean) {
    useDrafts.getState().clear(agentId);
    try {
      await rpc(
        agentId,
        excludeFromContext
          ? { type: "bash", command, excludeFromContext }
          : { type: "bash", command },
      );
    } catch (error) {
      restore(message);
      toast.error(errorMessage(error));
    }
  }

  async function send(behavior?: "steer" | "followUp") {
    const typed = text.trim();
    if (!ready || (typed === "" && attachments.length === 0)) return;
    onSubmit?.();

    if (attachments.length === 0) {
      const bash = parseBash(typed);
      if (bash) {
        await runBash(typed, bash.command, bash.excludeFromContext);
        return;
      }
      // Other slash commands (extension, skill, template) go to pi as a prompt.
      const slash = parseSlash(typed);
      if (slash && findBuiltin(slash.name)) {
        useDrafts.getState().clear(agentId);
        await runBuiltin(slash.name, slash.args);
        return;
      }
    }

    const images: ImageContent[] = [];
    let fileBlocks = "";
    for (const attachment of attachments) {
      if (attachment.kind === "image") images.push(attachment.image);
      else fileBlocks += formatFileBlock({ name: attachment.name, text: attachment.text });
    }
    const message = composePromptMessage(typed, fileBlocks);
    const base = images.length > 0 ? { message, images } : { message };
    const command: RpcCommandBody = running
      ? { type: "prompt", ...base, streamingBehavior: behavior ?? "steer" }
      : { type: "prompt", ...base };
    const size = new Blob([JSON.stringify(command)]).size;
    if (size > RPC_BODY_LIMIT) {
      toast.error(
        `Attachments are too large to send: ${(size / MB).toFixed(1)} MB of ${RPC_BODY_LIMIT / MB} MB`,
      );
      return;
    }
    useDrafts.getState().clear(agentId);
    const sessionFile = store.getState().agent.sessionFile;
    try {
      await rpc(agentId, command);
    } catch (error) {
      restore(typed, attachments);
      toast.error(errorMessage(error));
      return;
    }
    // Only what the user typed: not attached files, nor a skill command's name.
    void openSentPrs(sessionFile, prRefNumbers(splitSkillCommand(typed)?.args ?? typed));
  }

  async function pick(item: SlashItem) {
    setMenuIndex(0);
    if (item.source === "builtin" && item.argumentHint === undefined) {
      setText("");
      await runBuiltin(item.name, "");
      return;
    }
    setText(`/${item.name} `);
    textareaRef.current?.focus();
  }

  /**
   * Pasted files are attached, except alongside both `text/plain` and `text/html`: screenshots
   * carry only the image, the browser's Copy Image adds `text/html`, Finder files in Chrome add
   * `text/plain`, but rich text from Word, Excel, Pages or Notes carries both plus an image of
   * the text, and pastes as text.
   */
  function onPaste(event: ClipboardEvent<HTMLTextAreaElement>) {
    const { files, types } = event.clipboardData;
    if (!ready || files.length === 0) return;
    if (types.includes("text/plain") && types.includes("text/html")) return;
    event.preventDefault();
    void attachFiles([...files]);
  }

  /**
   * Steps through prompt history, older (1) from the start of the text or newer (-1) from its
   * end; returns whether the key was taken. Browsing starts only from an empty composer, so a
   * draft is never swapped out. Elsewhere the arrow first moves the caret natively, so the next
   * press steps without measuring wrapped lines.
   */
  function browseHistory(el: HTMLTextAreaElement, step: 1 | -1): boolean {
    const { selectionStart: start, selectionEnd: end } = el;
    if (start !== end || start !== (step === 1 ? 0 : el.value.length)) return false;
    const { drafts, recall } = useDrafts.getState();
    const shown = drafts[agentId]?.historyIndex;
    if (step === 1) {
      if (shown === undefined && el.value !== "") return false;
      const index = shown === undefined ? 0 : shown + 1;
      const entry = history[index];
      // At the oldest entry the key does nothing.
      if (entry === undefined) return shown !== undefined;
      recall(agentId, entry, caretAt(0), index);
      return true;
    }
    if (shown === undefined) return false;
    const index = shown - 1;
    const entry = index >= 0 ? history[index] : undefined;
    if (entry === undefined) recall(agentId, "", caretAt(0), undefined);
    else recall(agentId, entry, caretAt(entry.length), index);
    return true;
  }

  function onKeyDown(event: KeyboardEvent<HTMLTextAreaElement>) {
    if (menuOpen) {
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        event.preventDefault();
        const delta = event.key === "ArrowDown" ? 1 : -1;
        setMenuIndex((activeIndex + delta + menuItems.length) % menuItems.length);
        return;
      }
      if ((event.key === "Enter" && !event.shiftKey) || event.key === "Tab") {
        if (event.nativeEvent.isComposing) return;
        event.preventDefault();
        const item = menuItems[activeIndex];
        if (item) void pick(item);
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        setMenuDismissed(true);
        return;
      }
    }
    // Stop's key, as in pi, so a run stays stoppable while Stop gives way to a draft.
    if (event.key === "Escape" && running && !event.nativeEvent.isComposing) {
      event.preventDefault();
      if (!stopping) void stop();
      return;
    }
    if (event.key === "ArrowUp" || event.key === "ArrowDown") {
      const modified = event.shiftKey || event.altKey || event.metaKey || event.ctrlKey;
      if (modified || event.nativeEvent.isComposing) return;
      if (browseHistory(event.currentTarget, event.key === "ArrowUp" ? 1 : -1)) {
        event.preventDefault();
      }
      return;
    }
    if (event.key !== "Enter" || event.shiftKey || event.nativeEvent.isComposing) return;
    if (isCoarsePointer()) return;
    event.preventDefault();
    void send(running && event.altKey ? "followUp" : "steer");
  }

  return (
    <div className="relative">
      {menuOpen && (
        <SlashMenu
          id={menuId}
          items={menuItems}
          active={activeIndex}
          onPick={(item) => void pick(item)}
          onHover={setMenuIndex}
        />
      )}
      <div
        data-testid="composer"
        data-variant={variant}
        className={cn(
          composerShellClass(variant),
          "transition-[box-shadow,border-radius] duration-(--t-enter) ease-standard",
        )}
      >
        {!pill && attachments.length > 0 && (
          <ul aria-label="Attachments" className="flex gap-2 overflow-x-auto px-(--inset) pt-4">
            {attachments.map((attachment, index) => (
              <li key={attachment.key} className="relative shrink-0">
                {attachment.kind === "image" ? (
                  <img
                    src={imageSrc(attachment.image)}
                    alt={attachment.name || `Image ${index + 1}`}
                    className="size-16 rounded-12 object-cover"
                  />
                ) : (
                  <div
                    title={attachment.name}
                    className="flex h-16 max-w-40 items-center gap-2 rounded-12 bg-chip px-3 text-meta"
                  >
                    <FileTextIcon className="size-(--ic-row) shrink-0 text-muted-foreground" />
                    <span className="truncate">{attachment.name}</span>
                  </div>
                )}
                <button
                  type="button"
                  aria-label={`Remove attachment ${index + 1}`}
                  onClick={() =>
                    setAttachments(attachments.filter((a) => a.key !== attachment.key))
                  }
                  className="absolute -top-1.5 -right-1.5 flex size-5 items-center justify-center rounded-full border bg-background shadow after:absolute after:-inset-3"
                >
                  <XIcon className="size-3" />
                </button>
              </li>
            ))}
          </ul>
        )}
        <ComposerInput
          ref={textareaRef}
          aria-label="Message"
          aria-autocomplete="list"
          aria-controls={menuOpen ? menuId : undefined}
          aria-activedescendant={menuOpen ? `${menuId}-${activeIndex}` : undefined}
          value={text}
          rows={1}
          disabled={!ready}
          placeholder={
            !ready ? "Waiting for pi…" : running ? "Steer or queue a message…" : "Message pi…"
          }
          onValueChange={updateText}
          onSelect={onEdit}
          onKeyDown={onKeyDown}
          onPaste={onPaste}
          onBlur={(event) => {
            onEdit(event);
            setMenuDismissed(false);
          }}
          wrapperClassName={pill ? "min-w-0 flex-1" : undefined}
          boxClassName={pill ? "px-1 py-0 whitespace-nowrap" : undefined}
          className={cn(
            "placeholder:text-muted-foreground disabled:cursor-not-allowed",
            pill
              ? "field-sizing-fixed h-6 min-h-0 overflow-hidden text-ellipsis"
              : "field-sizing-content max-h-[220px] min-h-9",
          )}
        />
        {/* The pill lays these out on its own row (`contents`), attach first. */}
        <div className={pill ? "contents" : "flex min-w-0 items-center gap-2 p-(--composer-pad)"}>
          <input
            ref={fileRef}
            type="file"
            multiple
            hidden
            data-testid="file-input"
            onChange={(event) => {
              void attachFiles([...(event.target.files ?? [])]);
              event.target.value = "";
            }}
          />
          <Button
            type="button"
            variant="ghost"
            size="icon"
            aria-label="Attach file"
            title="Attach file"
            className={cn(QUIET_ROUND, pill && "order-first")}
            disabled={!ready}
            onClick={() => fileRef.current?.click()}
          >
            <PlusIcon />
          </Button>
          {!pill && status !== undefined && (
            <div className="flex flex-[1_0_auto] items-center">{status}</div>
          )}
          {!pill && <ModelPicker />}
          {!pill && status === undefined && <span className="flex-1" />}
          {running ? (
            hasDraft ? (
              <>
                <Button
                  type="button"
                  variant="ghost"
                  title="Queue after this run"
                  className="h-(--btn) shrink-0 rounded-full bg-chip px-4 font-normal text-subtle-foreground hover:bg-accent"
                  disabled={!canSend}
                  onClick={() => void send("followUp")}
                >
                  Queue
                </Button>
                <Button
                  type="button"
                  size="icon"
                  aria-label="Steer"
                  title="Steer — send now"
                  data-tone={sendTone}
                  className={cn(ROUND, TONE[sendTone])}
                  disabled={!canSend}
                  onClick={() => void send("steer")}
                >
                  <ArrowUpIcon strokeWidth={2.25} />
                </Button>
              </>
            ) : (
              <Button
                type="button"
                variant="ghost"
                size="icon"
                aria-label="Stop"
                title="Stop (Esc)"
                className={cn(QUIET_ROUND, "text-foreground")}
                disabled={stopping}
                onClick={() => void stop()}
              >
                <StopGlyph />
              </Button>
            )
          ) : (
            <Button
              type="button"
              size="icon"
              aria-label="Send"
              title="Send"
              data-tone={sendTone}
              className={cn(ROUND, TONE[sendTone])}
              disabled={!canSend}
              onClick={() => void send()}
            >
              <ArrowUpIcon strokeWidth={2.25} />
            </Button>
          )}
        </div>
      </div>
    </div>
  );
}
