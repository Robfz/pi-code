import { renderHook } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import {
  DEFAULT_REVIEW,
  pageTabs,
  paneTabs,
  prNumberOf,
  prTab,
  tabOf,
  useOpeningPrs,
  useReview,
  useReviewStore,
} from "./review-state";

const review = (agentId: string) => useReviewStore.getState().reviews[agentId] ?? DEFAULT_REVIEW;
const stored = () => JSON.parse(localStorage.getItem("pi-code:review") ?? "null")?.state;

/** A reload: the in-memory state is gone and the persisted one is read back. */
async function reload() {
  const saved = localStorage.getItem("pi-code:review") ?? "";
  useReviewStore.setState({ reviews: {} });
  localStorage.setItem("pi-code:review", saved);
  await useReviewStore.persist.rehydrate();
}

describe("review state", () => {
  it("reads defaults for an unknown conversation", () => {
    const { result } = renderHook(() => useReview("a1"));
    expect(result.current).toEqual({
      paneOpen: false,
      tab: "changes",
      diff: { mode: "uncommitted", uncommitted: false },
      files: { query: "" },
      tree: { collapsed: [] },
    });
  });

  it("offers a tab per open PR after the static ones; the phone page has no Tree", () => {
    const prs = [{ number: 12 }, { number: 7 }];
    expect(paneTabs([], [])).toEqual(["changes", "files", "tree"]);
    expect(paneTabs(prs, [])).toEqual(["changes", "files", "tree", "pr:12", "pr:7"]);
    expect(pageTabs([], [])).toEqual(["changes", "files"]);
    expect(pageTabs(prs, [])).toEqual(["changes", "files", "pr:12", "pr:7"]);
    expect(prTab(12)).toBe("pr:12");
    expect(prNumberOf("pr:12")).toBe(12);
    expect(prNumberOf("files")).toBeUndefined();
  });

  it("offers the PRs being opened after the open ones, each once", () => {
    const prs = [{ number: 12 }];
    expect(paneTabs(prs, [3, 12])).toEqual(["changes", "files", "tree", "pr:12", "pr:3"]);
    expect(pageTabs(prs, [3])).toEqual(["changes", "files", "pr:12", "pr:3"]);
    expect(tabOf({ tab: "pr:3" }, paneTabs([], [3]))).toBe("pr:3");
  });

  it("tracks the PRs being opened per conversation, not persisted", () => {
    const { addOpening, removeOpening, openPane } = useReviewStore.getState();
    const opening = (agentId: string) => useReviewStore.getState().opening[agentId];
    addOpening("a1", [3, 4]);
    addOpening("a1", [4, 5]);
    openPane("a1");
    expect(opening("a1")).toEqual([3, 4, 5]);
    expect(opening("a2")).toBeUndefined();
    removeOpening("a1", [3, 5]);
    expect(opening("a1")).toEqual([4]);
    expect(stored()).toEqual({ reviews: { a1: { paneOpen: true, tab: "changes" } } });
    const { result } = renderHook(() => useOpeningPrs("a2"));
    expect(result.current).toEqual([]);
  });

  it("shows the stored tab, or Changes when the host doesn't offer it", () => {
    expect(tabOf({ tab: "files" }, paneTabs([], []))).toBe("files");
    expect(tabOf({ tab: "pr:12" }, paneTabs([{ number: 12 }], []))).toBe("pr:12");
    // A PR that isn't open (any more), and Tree on the phone page.
    expect(tabOf({ tab: "pr:12" }, paneTabs([{ number: 7 }], []))).toBe("changes");
    expect(tabOf({ tab: "tree" }, pageTabs([], []))).toBe("changes");
  });

  it("shows Files in place of Changes outside a git repository", () => {
    expect(tabOf({ tab: "changes" }, paneTabs([], []), false)).toBe("files");
    expect(tabOf({ tab: "tree" }, pageTabs([], []), false)).toBe("files");
    expect(tabOf({ tab: "tree" }, paneTabs([], []), false)).toBe("tree");
  });

  it("leaves a closed PR's tab for Changes, only when it's the conversation's tab", () => {
    const { openPane, leaveTab } = useReviewStore.getState();
    openPane("a1", prTab(7));
    leaveTab("a1", prTab(12));
    expect(review("a1").tab).toBe("pr:7");
    leaveTab("a1", prTab(7));
    expect(review("a1")).toMatchObject({ paneOpen: true, tab: "changes" });
  });

  it("toggles the tree's collapsed branch points, without persisting them", () => {
    const { openPane, toggleTreeBranch } = useReviewStore.getState();
    openPane("a1", "tree");
    toggleTreeBranch("a1", "e1");
    toggleTreeBranch("a1", "e2");
    expect(review("a1").tree.collapsed).toEqual(["e1", "e2"]);
    toggleTreeBranch("a1", "e1");
    expect(review("a1").tree.collapsed).toEqual(["e2"]);
    expect(localStorage.getItem("pi-code:review")).not.toContain("e2");
  });

  it("updates one conversation's entry", () => {
    const { openPane, togglePane, setTab, setDiffMode, openFile, setFilesQuery } =
      useReviewStore.getState();
    setTab("a1", "files");
    openPane("a1");
    expect(review("a1")).toMatchObject({ paneOpen: true, tab: "files" });
    togglePane("a1");
    openPane("a1", "changes");
    expect(review("a1")).toMatchObject({ paneOpen: true, tab: "changes" });

    setDiffMode("a1", { mode: "branch" });
    setDiffMode("a1", { base: "dev", uncommitted: true });
    expect(review("a1").diff).toEqual({ mode: "branch", base: "dev", uncommitted: true });

    setFilesQuery("a1", "gitts");
    openFile("a1", "src/a.ts", { start: 3, end: 4 });
    const first = review("a1").files.target?.nonce;
    expect(review("a1")).toMatchObject({
      tab: "files",
      files: { query: "gitts", path: "src/a.ts", target: { start: 3, end: 4 } },
    });
    openFile("a1", "src/a.ts", { start: 3, end: 4 });
    expect(review("a1").files.target?.nonce).not.toBe(first);
    openFile("a1", "src/b.ts", { start: 1, end: 1 }, "3f2a9c1");
    expect(review("a1").files).toMatchObject({ path: "src/b.ts", rev: "3f2a9c1" });
    openFile("a1", "src/b.ts");
    expect(review("a1").files).toEqual({ query: "gitts", path: "src/b.ts" });
    useReviewStore.getState().closeFile("a1");
    expect(review("a1")).toMatchObject({ tab: "files", files: { query: "gitts" } });
    expect(review("a1").files.path).toBeUndefined();

    expect(review("a2")).toBe(DEFAULT_REVIEW);
  });

  it("toggles a tab: opens the pane on it, closes the pane when it already shows it", () => {
    const { toggleTab } = useReviewStore.getState();
    const tabs = paneTabs([], []);
    toggleTab("a1", "tree", tabs);
    expect(review("a1")).toMatchObject({ paneOpen: true, tab: "tree" });
    toggleTab("a1", "files", tabs);
    expect(review("a1")).toMatchObject({ paneOpen: true, tab: "files" });
    toggleTab("a1", "files", tabs);
    expect(review("a1")).toMatchObject({ paneOpen: false, tab: "files" });
    toggleTab("a1", "files", tabs);
    expect(review("a1")).toMatchObject({ paneOpen: true, tab: "files" });
  });

  it("toggles from the tab shown: a pane on a PR's tab switches to Changes", () => {
    const { openPane, toggleTab } = useReviewStore.getState();
    const tabs = paneTabs([{ number: 7 }], []);
    openPane("a1", prTab(7));
    toggleTab("a1", "changes", tabs);
    expect(review("a1")).toMatchObject({ paneOpen: true, tab: "changes" });
    toggleTab("a1", "changes", tabs);
    expect(review("a1").paneOpen).toBe(false);
    // A closed PR's tab shows as Changes, which the toggle then closes.
    openPane("a1", prTab(7));
    toggleTab("a1", "changes", paneTabs([], []));
    expect(review("a1").paneOpen).toBe(false);
  });

  it("persists only open panes, with their tab", async () => {
    const { openPane, togglePane, setDiffMode, setFilesQuery } = useReviewStore.getState();
    openPane("a1", "files");
    setDiffMode("a1", { mode: "branch", base: "dev" });
    setFilesQuery("a1", "gitts");
    openPane("a2");
    togglePane("a2");
    setDiffMode("a3", { mode: "branch" });
    expect(stored()).toEqual({ reviews: { a1: { paneOpen: true, tab: "files" } } });

    await reload();
    expect(useReviewStore.getState().reviews).toEqual({
      a1: { ...DEFAULT_REVIEW, paneOpen: true, tab: "files" },
    });

    useReviewStore.getState().togglePane("a1");
    expect(stored()).toEqual({ reviews: {} });
    await reload();
    expect(useReviewStore.getState().reviews).toEqual({});
  });

  it("reads a stored pane without a tab, or with an unknown one, on Changes", async () => {
    localStorage.setItem(
      "pi-code:review",
      JSON.stringify({
        state: {
          reviews: {
            a1: { paneOpen: true },
            a2: { paneOpen: true, tab: "terminal" },
            a3: { paneOpen: true, tab: "pr:0" },
            a4: { paneOpen: true, tab: "pr:12" },
          },
        },
        version: 0,
      }),
    );
    await useReviewStore.persist.rehydrate();
    expect(useReviewStore.getState().reviews).toEqual({
      a1: { ...DEFAULT_REVIEW, paneOpen: true },
      a2: { ...DEFAULT_REVIEW, paneOpen: true },
      a3: { ...DEFAULT_REVIEW, paneOpen: true },
      a4: { ...DEFAULT_REVIEW, paneOpen: true, tab: "pr:12" },
    });
  });
});
