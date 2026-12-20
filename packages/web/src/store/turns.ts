/**
 * The transcript as turns (`docs/design/09-ui-overhaul.md`, "Turns"): the active branch split at
 * each user message, each turn a list of steps.
 */

import {
  type AssistantMessage,
  effectiveStopReason,
  type SessionEntry,
  thinkingKey,
  type UserMessage,
} from "@pi-code/protocol";
import { countPatchLines } from "@/components/diff/parse-patch";
import { entryView } from "@/features/conversation/transcript/entry-view";
import { lineCount } from "@/lib/content";
import { cwdRelative } from "@/lib/paths";
import { argPath, asRecord, str } from "@/lib/record";
import { SPAWN_TOOL_NAME, subagentCost } from "@/lib/subagent-details";
import type { ConversationState } from "./conversation-store";
import { memoByIdentity, selectActiveBranch } from "./selectors";

/** One thing a turn shows. `entryId` is the committed entry it comes from. */
export type Step =
  | { kind: "text"; key: string; entryId?: string; text: string; streaming?: boolean }
  | {
      kind: "thinking";
      key: string;
      entryId?: string;
      text: string;
      redacted: boolean;
      /** A streaming block not done yet. */
      live?: boolean;
      startedAt?: number;
      endedAt?: number;
      /** Its `thinkingMs` key (`thinkingKey`) once committed. */
      durationKey?: string;
    }
  | {
      kind: "tool";
      key: string;
      entryId?: string;
      toolCallId: string;
      toolName: string;
      args: unknown;
      /** Raw arguments while the assistant streams the call. */
      argsText?: string;
      streaming?: boolean;
    }
  /** An assistant message's error, aborted or truncated notice. */
  | { kind: "stop"; key: string; entryId: string; message: AssistantMessage }
  /** Any other entry the transcript shows (`entryView`: `!cmd`, custom messages, dividers, markers). */
  | { kind: "entry"; key: string; entryId: string; entry: SessionEntry };

export interface Turn {
  /** The user entry's id; "start" for entries before the first user message. */
  id: string;
  user?: UserMessage;
  /** The turn's entries after its user message. */
  entries: SessionEntry[];
  steps: Step[];
}

/** The id of the turn a pending user message starts. */
export const PENDING_TURN_ID = "pending";

/**
 * Key of a text or thinking block, shared by its streaming and committed forms: its `thinkingKey`
 * (a streaming message without a timestamp has `live:` keys).
 */
export function blockKey(timestamp: number | undefined, index: number): string {
  return timestamp === undefined ? `live:${index}` : thinkingKey(timestamp, index);
}

function assistantSteps(entryId: string, message: AssistantMessage): Step[] {
  const steps: Step[] = [];
  message.content.forEach((block, index) => {
    const key = blockKey(message.timestamp, index);
    if (block.type === "text") {
      if (block.text.trim() !== "") steps.push({ kind: "text", key, entryId, text: block.text });
    } else if (block.type === "thinking") {
      const redacted = block.redacted === true;
      if (!redacted && block.thinking.trim() === "") return;
      steps.push({
        kind: "thinking",
        key,
        entryId,
        text: block.thinking,
        redacted,
        durationKey: key,
      });
    } else if (block.type === "toolCall") {
      steps.push({
        kind: "tool",
        key: block.id,
        entryId,
        toolCallId: block.id,
        toolName: block.name,
        args: block.arguments,
      });
    }
  });
  const reason = effectiveStopReason(message);
  if (reason === "error" || reason === "aborted" || reason === "length") {
    steps.push({ kind: "stop", key: `${entryId}:stop`, entryId, message });
  }
  return steps;
}

/** An entry's steps, memoized on it so unchanged entries keep their step objects. */
const entrySteps = memoByIdentity((entry: SessionEntry): Step[] => {
  if (entry.type === "message" && entry.message.role === "assistant") {
    return assistantSteps(entry.id, entry.message);
  }
  return entryView(entry) ? [{ kind: "entry", key: entry.id, entryId: entry.id, entry }] : [];
});

/** A session's starting settings, which the composer's model picker already shows. */
const isStartSetting = (step: Step) =>
  step.kind === "entry" &&
  (step.entry.type === "model_change" || step.entry.type === "thinking_level_change");

/** The latest turn built from each turn's first entry, reused while its entries are the same. */
const builtTurns = new WeakMap<SessionEntry, Turn>();

function sameEntries(a: readonly SessionEntry[], b: readonly SessionEntry[]): boolean {
  return a.length === b.length && a.every((entry, index) => entry === b[index]);
}

/**
 * Split at each user message. A turn whose entries are unchanged keeps its identity, so a commit
 * re-renders only the turn it lands in.
 */
function buildTurns(branch: SessionEntry[]): Turn[] {
  const groups: { head: SessionEntry; id: string; user?: UserMessage; entries: SessionEntry[] }[] =
    [];
  for (const entry of branch) {
    if (entry.type === "message" && entry.message.role === "user") {
      groups.push({ head: entry, id: entry.id, user: entry.message, entries: [] });
      continue;
    }
    if (groups.length === 0) groups.push({ head: entry, id: "start", entries: [] });
    groups.at(-1)?.entries.push(entry);
  }
  return groups.map(({ head, id, user, entries }) => {
    const previous = builtTurns.get(head);
    if (previous && sameEntries(previous.entries, entries)) return previous;
    const steps = entries.flatMap(entrySteps);
    const turn: Turn = {
      id,
      user,
      entries,
      steps: user ? steps : steps.filter((step) => !isStartSetting(step)),
    };
    builtTurns.set(head, turn);
    return turn;
  });
}

const turnsOf = memoByIdentity(buildTurns);

/** Turns of the active branch (memoized on it). */
export const selectTurns = (s: ConversationState): Turn[] => turnsOf(selectActiveBranch(s));

/** A running conversation with nothing to show yet: no visible entry, nothing pending or running. */
export const selectEmpty = (s: ConversationState): boolean =>
  s.hydrated &&
  s.agent.status !== "exited" &&
  !s.live.run.active &&
  s.live.streaming === undefined &&
  s.live.pendingUser === undefined &&
  Object.keys(s.live.bash).length === 0 &&
  selectTurns(s).every((turn) => !turn.user && turn.steps.length === 0);

/** A file a turn changed, in the order it was first changed. */
export interface TurnFile {
  /** As the tool was given it, relative to the conversation's cwd when inside it. */
  path: string;
  additions: number;
  deletions: number;
  /** Only `write` touched it (a new file or a replaced one: pi doesn't say which). */
  written: boolean;
}

export interface TurnStats {
  /** From the user message to the end of the last assistant message. */
  durationMs?: number;
  /** Assistant usage plus `spawn` results' subagent usage. */
  cost: number;
  /** Distinct paths of successful `edit` and `write` calls, with their line counts. */
  files?: { additions: number; deletions: number; list: TurnFile[] };
  /** The text steps after the last thinking or tool step, joined by a blank line. */
  finalText?: string;
}

/** Index of the last thinking or tool step (-1 without one): the final text comes after it. */
export function lastWorkIndex(steps: readonly Step[]): number {
  return steps.findLastIndex((step) => step.kind === "thinking" || step.kind === "tool");
}

/** Final text of a list of steps (see `TurnStats.finalText`). */
export function finalText(steps: readonly Step[]): string | undefined {
  const texts = steps
    .slice(lastWorkIndex(steps) + 1)
    .flatMap((step) => (step.kind === "text" ? [step.text] : []));
  return texts.length > 0 ? texts.join("\n\n") : undefined;
}

const sum = <T>(items: T[], value: (item: T) => number) =>
  items.reduce((total, item) => total + value(item), 0);

/** `cwd` makes paths relative, so a file edited by absolute and by relative path counts once. */
export function turnStats(turn: Turn, cwd = ""): TurnStats {
  let cost = 0;
  let lastAssistant: AssistantMessage | undefined;
  const calls = new Map<string, unknown>();
  const files = new Map<string, TurnFile>();

  for (const entry of turn.entries) {
    if (entry.type !== "message") continue;
    const message = entry.message;
    if (message.role === "assistant") {
      lastAssistant = message;
      cost += message.usage?.cost?.total ?? 0;
      for (const block of message.content) {
        if (block.type === "toolCall") calls.set(block.id, block.arguments);
      }
    } else if (message.role === "toolResult") {
      if (message.toolName === SPAWN_TOOL_NAME) cost += subagentCost(message);
      if (message.isError || (message.toolName !== "edit" && message.toolName !== "write")) {
        continue;
      }
      const args = calls.get(message.toolCallId);
      const arg = argPath(args);
      if (!arg) continue;
      const path = cwdRelative(arg, cwd);
      const file = files.get(path) ?? { path, additions: 0, deletions: 0, written: true };
      files.set(path, file);
      if (message.toolName === "write") {
        file.additions += lineCount(str(args, "content") ?? "");
      } else {
        file.written = false;
        const patch = str(asRecord(message.details), "patch");
        if (patch) {
          const counts = countPatchLines(patch);
          file.additions += counts.additions;
          file.deletions += counts.deletions;
        }
      }
    }
  }

  return {
    durationMs:
      turn.user && lastAssistant
        ? lastAssistant.timestamp + (lastAssistant.durationMs ?? 0) - turn.user.timestamp
        : undefined,
    cost,
    files:
      files.size > 0
        ? {
            additions: sum([...files.values()], (file) => file.additions),
            deletions: sum([...files.values()], (file) => file.deletions),
            list: [...files.values()],
          }
        : undefined,
    finalText: finalText(turn.steps),
  };
}
