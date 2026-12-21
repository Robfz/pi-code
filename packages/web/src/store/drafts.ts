/**
 * Composer drafts, one per conversation (`docs/design/07-code-review.md`, "Draft store"). The
 * composer's only text state, so a draft survives navigating away from the conversation and
 * back, also while browsing prompt history. Each non-empty draft's text and selection are
 * persisted (`pi-code:drafts`, see `draftStorage`), so they also survive a reload; attachments,
 * which can be large images, last for the tab's lifetime. The live registry prunes the drafts of
 * conversations that a baseline no longer lists.
 */

import { create } from "zustand";
import { type PersistStorage, persist } from "zustand/middleware";
import type { Attachment } from "@/features/conversation/attachments";

export interface DraftSelection {
  start: number;
  end: number;
}

export interface Draft {
  text: string;
  /** The textarea's selection, updated on input, select and blur. */
  selection: DraftSelection;
  attachments: Attachment[];
  /** Bumped by changes made outside the composer; the composer then focuses and applies `selection`. */
  external: number;
  /** While browsing prompt history, the entry shown (0 is the newest). */
  historyIndex?: number;
}

interface Drafts {
  drafts: Record<string, Draft>;
  /** Typing and caret moves; a no-op when neither text nor selection changed. */
  edit(agentId: string, text: string, selection: DraftSelection): void;
  setAttachments(agentId: string, attachments: Attachment[]): void;
  /** Fork, share, `set_editor_text`, Stop & edit: the caret goes to the end; ends browsing. */
  replace(agentId: string, text: string): void;
  /** Prompt history: shows `text` at `selection`, entry `historyIndex` (none ends browsing). */
  recall(
    agentId: string,
    text: string,
    selection: DraftSelection,
    historyIndex: number | undefined,
  ): void;
  /** Replace the selection with `ref`, spaced from its neighbours; the caret goes after it. */
  insertReference(agentId: string, ref: string): void;
  /** On send; ends browsing. */
  clear(agentId: string): void;
  /** Drops the drafts of the conversations `keep` rejects (closed ones). */
  prune(keep: (agentId: string) => boolean): void;
}

/** What's stored of a draft. */
type StoredDraft = Pick<Draft, "text" | "selection">;

export const EMPTY_DRAFT: Draft = {
  text: "",
  selection: { start: 0, end: 0 },
  attachments: [],
  external: 0,
};

export const caretAt = (offset: number): DraftSelection => ({ start: offset, end: offset });

const STORAGE_KEY = "pi-code:drafts";

type StoredDrafts = Record<string, StoredDraft>;

interface PersistedDrafts {
  drafts: StoredDrafts;
}

/** A stored selection within `text`, else the caret at its end (another build may store none). */
function storedSelection(selection: unknown, text: string): DraftSelection {
  const { start, end } = (selection ?? {}) as Partial<Record<keyof DraftSelection, unknown>>;
  const valid = (n: unknown): n is number => Number.isInteger(n) && (n as number) >= 0;
  if (!valid(start) || !valid(end) || start > end || end > text.length) {
    return caretAt(text.length);
  }
  return { start, end };
}

/** The valid non-empty drafts in what storage held. */
function storedDrafts(persisted: unknown): StoredDrafts {
  const entries = (persisted as { drafts?: unknown } | undefined)?.drafts;
  const drafts: StoredDrafts = {};
  if (typeof entries !== "object" || entries === null) return drafts;
  for (const [agentId, entry] of Object.entries(
    entries as Record<string, { text?: unknown; selection?: unknown } | null>,
  )) {
    const text = entry?.text;
    if (typeof text !== "string" || text === "") continue;
    drafts[agentId] = { text, selection: storedSelection(entry?.selection, text) };
  }
  return drafts;
}

/**
 * localStorage that swallows errors (quota, unavailable storage, corrupt JSON) instead of
 * throwing out of a keystroke: drafts then stay in memory, and the next write tries again.
 */
const draftStorage: PersistStorage<PersistedDrafts> = {
  getItem: (name) => {
    try {
      return JSON.parse(localStorage.getItem(name) ?? "null");
    } catch {
      return null;
    }
  },
  setItem: (name, value) => {
    try {
      localStorage.setItem(name, JSON.stringify(value));
    } catch {
      // Not persisted.
    }
  },
  removeItem: (name) => {
    try {
      localStorage.removeItem(name);
    } catch {
      // Not persisted.
    }
  },
};

export const useDrafts = create<Drafts>()(
  persist(
    (set, get) => {
      const update = (agentId: string, change: (draft: Draft) => Partial<Draft>) =>
        set((state) => {
          const draft = state.drafts[agentId] ?? EMPTY_DRAFT;
          return { drafts: { ...state.drafts, [agentId]: { ...draft, ...change(draft) } } };
        });

      return {
        drafts: {},
        edit: (agentId, text, selection) => {
          const draft = get().drafts[agentId] ?? EMPTY_DRAFT;
          const same =
            draft.text === text &&
            draft.selection.start === selection.start &&
            draft.selection.end === selection.end;
          if (!same) update(agentId, () => ({ text, selection }));
        },
        setAttachments: (agentId, attachments) => update(agentId, () => ({ attachments })),
        replace: (agentId, text) =>
          update(agentId, (draft) => ({
            text,
            selection: caretAt(text.length),
            external: draft.external + 1,
            historyIndex: undefined,
          })),
        recall: (agentId, text, selection, historyIndex) =>
          update(agentId, (draft) => ({
            text,
            selection,
            external: draft.external + 1,
            historyIndex,
          })),
        insertReference: (agentId, ref) =>
          update(agentId, (draft) => {
            const { text } = draft;
            const start = Math.min(draft.selection.start, text.length);
            const end = Math.min(Math.max(draft.selection.end, start), text.length);
            const before = text.slice(0, start);
            const after = text.slice(end);
            const inserted = `${before === "" || /\s$/.test(before) ? "" : " "}${ref}${/^\s/.test(after) ? "" : " "}`;
            return {
              text: before + inserted + after,
              selection: caretAt(start + inserted.length),
              external: draft.external + 1,
            };
          }),
        clear: (agentId) =>
          update(agentId, () => ({
            text: "",
            selection: caretAt(0),
            attachments: [],
            historyIndex: undefined,
          })),
        prune: (keep) => {
          const { drafts } = get();
          if (Object.keys(drafts).every((id) => keep(id))) return;
          set({ drafts: Object.fromEntries(Object.entries(drafts).filter(([id]) => keep(id))) });
        },
      };
    },
    {
      name: STORAGE_KEY,
      storage: draftStorage,
      partialize: (state): PersistedDrafts => ({
        drafts: Object.fromEntries(
          Object.entries(state.drafts)
            .filter(([, draft]) => draft.text !== "")
            .map(([agentId, { text, selection }]) => [agentId, { text, selection }]),
        ),
      }),
      merge: (persisted, current) => {
        const drafts = { ...current.drafts };
        for (const [agentId, stored] of Object.entries(storedDrafts(persisted))) {
          drafts[agentId] = { ...(drafts[agentId] ?? EMPTY_DRAFT), ...stored };
        }
        return { ...current, drafts };
      },
    },
  ),
);
