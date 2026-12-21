/**
 * Per-conversation review state (`docs/design/07-code-review.md`, "Review state"): the desktop
 * pane, the active tab (a static one or a PR's, `docs/design/10-pr-review.md`), the Changes
 * mode, the Files search and open file, and the Tree tab's collapsed branch points; and the PRs
 * being opened. Only open panes and their tab are persisted (`pi-code:review`); the rest lasts
 * for the tab's lifetime.
 */

import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";

/** The desktop pane's element id, which the conversation header's Review toggle controls. */
export const REVIEW_PANE_ID = "review-pane";

/** The tabs every review panel has, before its PRs' (`pr:<number>`). */
export const STATIC_TABS = ["changes", "files", "tree"] as const;
export type StaticTab = (typeof STATIC_TABS)[number];
/** A static tab, or a PR's tab. */
export type ReviewTab = StaticTab | `pr:${number}`;

export const TAB_LABEL: Record<StaticTab, string> = {
  changes: "Changes",
  files: "Files",
  tree: "Tree",
};

/** The tab of PR `number`. */
export function prTab(number: number): ReviewTab {
  return `pr:${number}`;
}

/** The PR number of a PR tab; `undefined` for a static tab. */
export function prNumberOf(tab: ReviewTab): number | undefined {
  return tab.startsWith("pr:") ? Number(tab.slice(3)) : undefined;
}

/**
 * The desktop pane's tabs: the static ones, then one per open PR (`prs`, in tab order), then one
 * per PR being opened (`opening`) and not open yet.
 */
export function paneTabs(
  prs: readonly { number: number }[],
  opening: readonly number[],
): readonly ReviewTab[] {
  const numbers = prs.map((pr) => pr.number);
  const pending = opening.filter((number) => !numbers.includes(number));
  return [...STATIC_TABS, ...[...numbers, ...pending].map(prTab)];
}

/** The phone page's tabs: the pane's but Tree, which has a page of its own. */
export function pageTabs(
  prs: readonly { number: number }[],
  opening: readonly number[],
): readonly ReviewTab[] {
  return paneTabs(prs, opening).filter((tab) => tab !== "tree");
}

/**
 * The tab a host offering `tabs` shows: the stored tab, or Changes when it isn't offered; Files in
 * place of Changes outside a git repository (`inRepo` false), where Changes is disabled.
 */
export function tabOf(
  { tab }: Pick<ReviewState, "tab">,
  tabs: readonly ReviewTab[],
  inRepo = true,
): ReviewTab {
  const shown = tabs.includes(tab) ? tab : "changes";
  return shown === "changes" && !inRepo ? "files" : shown;
}

const isReviewTab = (value: unknown): value is ReviewTab =>
  STATIC_TABS.includes(value as StaticTab) ||
  (typeof value === "string" && /^pr:[1-9][0-9]*$/.test(value));

export type DiffModeName = "uncommitted" | "branch";

export interface DiffMode {
  mode: DiffModeName;
  /** The chosen base branch; the detected default applies until one is chosen. */
  base?: string;
  /** Branch mode: include uncommitted and untracked changes. */
  uncommitted: boolean;
}

/** New-side lines to highlight; a new `nonce` scrolls to them again. */
export interface FileTarget {
  start: number;
  end: number;
  nonce: number;
}

export interface ReviewState {
  /** Desktop only. */
  paneOpen: boolean;
  /** The tab last picked, else the persisted one: see `tabOf`. */
  tab: ReviewTab;
  diff: DiffMode;
  /** The open file, as committed in `rev` when set, else its working-tree copy. */
  files: { query: string; path?: string; rev?: string; target?: FileTarget };
  /** Branch points collapsed in the session tree, by entry id. */
  tree: { collapsed: string[] };
}

export const DEFAULT_REVIEW: ReviewState = {
  paneOpen: false,
  tab: "changes",
  diff: { mode: "uncommitted", uncommitted: false },
  files: { query: "" },
  tree: { collapsed: [] },
};

interface ReviewStore {
  reviews: Record<string, ReviewState>;
  /** Per conversation, the PRs whose open request is in flight, in the order they started. */
  opening: Record<string, readonly number[]>;
  /** Marks PRs `numbers` as being opened. */
  addOpening(agentId: string, numbers: readonly number[]): void;
  /** Marks PRs `numbers` as no longer being opened, opened or not. */
  removeOpening(agentId: string, numbers: readonly number[]): void;
  /** Opens the pane, on `tab` or the stored one. */
  openPane(agentId: string, tab?: ReviewTab): void;
  togglePane(agentId: string): void;
  /** Opens the pane on `tab`, or closes it when it already shows `tab` (offering `tabs`). */
  toggleTab(agentId: string, tab: ReviewTab, tabs: readonly ReviewTab[]): void;
  setTab(agentId: string, tab: ReviewTab): void;
  /** Leaves `tab` (a closed PR's) for Changes when it's the conversation's tab. */
  leaveTab(agentId: string, tab: ReviewTab): void;
  setDiffMode(agentId: string, diff: Partial<DiffMode>): void;
  /** Shows `path` (as committed in `rev`, if given) in the Files tab, `target` lines highlighted. */
  openFile(agentId: string, path: string, target?: Omit<FileTarget, "nonce">, rev?: string): void;
  /** Back from the open file to the Files search. */
  closeFile(agentId: string): void;
  setFilesQuery(agentId: string, query: string): void;
  /** Collapses the tree's branch point `entryId`, or expands it when collapsed. */
  toggleTreeBranch(agentId: string, entryId: string): void;
}

let nextNonce = 1;

const NO_NUMBERS: readonly number[] = [];

export const useReviewStore = create<ReviewStore>()(
  persist(
    (set) => {
      const update = (agentId: string, change: (review: ReviewState) => Partial<ReviewState>) =>
        set((state) => {
          const review = state.reviews[agentId] ?? DEFAULT_REVIEW;
          return { reviews: { ...state.reviews, [agentId]: { ...review, ...change(review) } } };
        });
      const setOpening = (agentId: string, change: (numbers: readonly number[]) => number[]) =>
        set((state) => ({
          opening: { ...state.opening, [agentId]: change(state.opening[agentId] ?? NO_NUMBERS) },
        }));
      return {
        reviews: {},
        opening: {},
        addOpening: (agentId, numbers) =>
          setOpening(agentId, (opening) => [...new Set([...opening, ...numbers])]),
        removeOpening: (agentId, numbers) =>
          setOpening(agentId, (opening) => opening.filter((number) => !numbers.includes(number))),
        openPane: (agentId, tab) =>
          update(agentId, () => ({ paneOpen: true, ...(tab && { tab }) })),
        togglePane: (agentId) => update(agentId, (review) => ({ paneOpen: !review.paneOpen })),
        toggleTab: (agentId, tab, tabs) =>
          update(agentId, (review) => ({
            paneOpen: !(review.paneOpen && tabOf(review, tabs) === tab),
            tab,
          })),
        setTab: (agentId, tab) => update(agentId, () => ({ tab })),
        leaveTab: (agentId, tab) =>
          update(agentId, (review) => (review.tab === tab ? { tab: "changes" } : {})),
        setDiffMode: (agentId, diff) =>
          update(agentId, (review) => ({ diff: { ...review.diff, ...diff } })),
        openFile: (agentId, path, target, rev) =>
          update(agentId, (review) => ({
            tab: "files",
            files: {
              query: review.files.query,
              path,
              ...(rev !== undefined && { rev }),
              ...(target && { target: { ...target, nonce: nextNonce++ } }),
            },
          })),
        closeFile: (agentId) =>
          update(agentId, (review) => ({ files: { query: review.files.query } })),
        setFilesQuery: (agentId, query) =>
          update(agentId, (review) => ({ files: { ...review.files, query } })),
        toggleTreeBranch: (agentId, entryId) =>
          update(agentId, ({ tree }) => ({
            tree: {
              collapsed: tree.collapsed.includes(entryId)
                ? tree.collapsed.filter((id) => id !== entryId)
                : [...tree.collapsed, entryId],
            },
          })),
      };
    },
    {
      name: "pi-code:review",
      storage: createJSONStorage(() => localStorage),
      partialize: (state) => ({
        reviews: Object.fromEntries(
          Object.entries(state.reviews)
            .filter(([, review]) => review.paneOpen)
            .map(([agentId, review]) => [agentId, { paneOpen: true, tab: review.tab }]),
        ),
      }),
      merge: (persisted, current) => {
        const stored = (persisted as { reviews?: Record<string, { tab?: unknown }> } | undefined)
          ?.reviews;
        const reviews = { ...current.reviews };
        for (const [agentId, entry] of Object.entries(stored ?? {})) {
          // Other builds may store no tab or one this build lacks.
          const tab = isReviewTab(entry?.tab) ? entry.tab : "changes";
          reviews[agentId] = { ...(reviews[agentId] ?? DEFAULT_REVIEW), paneOpen: true, tab };
        }
        return { ...current, reviews };
      },
    },
  ),
);

/** The conversation's review state, with defaults. */
export function useReview(agentId: string): ReviewState {
  return useReviewStore((state) => state.reviews[agentId] ?? DEFAULT_REVIEW);
}

/** Whether the conversation's review pane is open (desktop); false without a conversation. */
export function usePaneOpen(agentId: string | undefined): boolean {
  return useReviewStore((state) =>
    agentId === undefined ? false : (state.reviews[agentId]?.paneOpen ?? false),
  );
}

/** The PRs being opened in the conversation (`opening`). */
export function useOpeningPrs(agentId: string): readonly number[] {
  return useReviewStore((state) => state.opening[agentId] ?? NO_NUMBERS);
}
