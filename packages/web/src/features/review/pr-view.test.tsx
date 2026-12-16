import type { GitFileDiff, PrAttachment } from "@pi-code/protocol";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { toast } from "sonner";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { stubCanvas } from "@/components/diff/testing";
import { queryKeys } from "@/lib/query-client";
import { DESKTOP_QUERY } from "@/lib/use-media-query";
import { useDrafts } from "@/store/drafts";
import { stubMatchMedia } from "@/test/dom-stubs";
import { makeAgent, makePr } from "@/test/fixtures";
import { type FetchCall, hydratedStore, renderWithStore, stubFetch } from "@/test/render";
import { useConversationPrs } from "./pr";
import { ReviewPanel } from "./review-panel";
import { pageTabs, prTab, useOpeningPrs, useReviewStore } from "./review-state";

beforeAll(stubCanvas);
beforeEach(() => {
  Element.prototype.scrollIntoView = () => {};
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  delete (Element.prototype as Partial<Element>).scrollIntoView;
});

const SESSION = "/sessions/s.jsonl";
const PR = makePr();

/** Old lines 1–3, new lines 1–3: line 2 changed. */
const patch = (path: string) =>
  [`--- a/${path}`, `+++ b/${path}`, "@@ -1,3 +1,3 @@", " one", "-two", "+TWO", " three", ""].join(
    "\n",
  );

const file = (path: string): GitFileDiff => ({
  path,
  status: "modified",
  binary: false,
  tooLarge: false,
  patch: patch(path),
});

/** The panel with the conversation's PRs as tabs, as the phone page hosts it. */
function Panel() {
  return <ReviewPanel agentId="a1" tabs={pageTabs(useConversationPrs(), useOpeningPrs("a1"))} />;
}

const DIFF: [number, unknown] = [
  200,
  { files: [file("a.ts")], oldRev: "aaaaaaa", newRev: "bbbbbbb" },
];

/**
 * The panel on PR 12's tab, its conversation's PRs `prs`; serves the diff, which answers `diff`
 * (default: one file), and refresh, which answers `refreshed` (default: the PR).
 */
async function renderTab(
  prs: PrAttachment[] = [PR],
  refreshed: [number, unknown] = [200, { pr: PR }],
  diff: () => [number, unknown] = () => DIFF,
) {
  useReviewStore.getState().setTab("a1", prTab(12));
  const fetched = stubFetch((call: FetchCall) => {
    if (call.url === "/api/agents/a1/git/diff") return diff();
    if (call.url === "/api/agents/a1/prs/12/refresh") return refreshed;
    return undefined;
  });
  const store = hydratedStore({ agent: makeAgent({ id: "a1", sessionFile: SESSION }) });
  const rendered = await renderWithStore(<Panel />, store);
  act(() => rendered.registry.live.setState({ prs: { [SESSION]: prs } }));
  return { ...rendered, calls: fetched.calls };
}

/** The PR diffs fetched (the Changes tab shows until the PRs arrive). */
const diffSearches = (calls: FetchCall[]) =>
  calls
    .filter((call) => call.url.endsWith("/git/diff") && call.search.startsWith("?pr="))
    .map((call) => call.search);

async function fileRow(path: string) {
  return (await screen.findAllByTestId("diff-file")).find(
    (r) => r.dataset.path === path,
  ) as HTMLElement;
}

async function tap(row: HTMLElement, side: "old" | "new", line: number) {
  const span = await waitFor(() => {
    const found = row.querySelector<HTMLElement>(`[data-line-${side}-num="${line}"]`);
    if (!found) throw new Error(`no ${side} line ${line}`);
    return found;
  });
  fireEvent.mouseDown(span);
  fireEvent.mouseUp(span);
}

describe("PR tab", () => {
  it("shows the header, the title and description, then the pinned diff", async () => {
    const { calls } = await renderTab();
    expect(await fileRow("a.ts")).toBeInTheDocument();
    expect(diffSearches(calls)).toEqual(["?pr=12"]);
    const header = screen.getByTestId("pr-header");
    expect(within(header).getByRole("link", { name: "#12" })).toHaveAttribute("href", PR.url);
    expect(header).toHaveTextContent("#12 Speed up the parser");
    expect(header).not.toHaveTextContent(/Merged|Closed|Outdated/);
    const description = screen.getByRole("region", { name: "Description" });
    expect(within(description).getByRole("heading", { name: PR.title })).toBeInTheDocument();
    expect(description).toHaveTextContent("Makes the parser faster.");
    // The header and description come before the diff.
    expect(
      description.compareDocumentPosition(await fileRow("a.ts")) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
  });

  it.each([
    ["merged", "Merged"],
    ["closed", "Closed"],
  ] as const)("shows a %s PR's state", async (state, label) => {
    await renderTab([{ ...PR, state }]);
    expect(await screen.findByTestId("pr-header")).toHaveTextContent(label);
  });

  it("shows Outdated · Refresh after newer pushes; Refresh re-pins the PR and reloads its diff", async () => {
    const { calls, registry } = await renderTab([{ ...PR, remoteHeadSha: "c".repeat(40) }]);
    const header = await screen.findByTestId("pr-header");
    expect(header).toHaveTextContent("Outdated ·");
    await fileRow("a.ts");
    expect(diffSearches(calls)).toHaveLength(1);
    await userEvent.setup().click(within(header).getByRole("button", { name: "Refresh" }));
    await waitFor(() =>
      expect(calls.filter((call) => call.method === "POST").map((call) => call.url)).toEqual([
        "/api/agents/a1/prs/12/refresh",
      ]),
    );
    // The server's `prs` frame with the re-pinned commits.
    const repinned = { ...PR, headSha: "c".repeat(40), remoteHeadSha: "c".repeat(40) };
    act(() => registry.live.setState({ prs: { [SESSION]: [repinned] } }));
    await waitFor(() => expect(diffSearches(calls)).toHaveLength(2));
    expect(screen.getByTestId("pr-header")).not.toHaveTextContent("Outdated");
  });

  it("toasts why a refresh failed, still Outdated", async () => {
    const error = vi.spyOn(toast, "error").mockImplementation(() => "");
    await renderTab(
      [{ ...PR, remoteHeadSha: "c".repeat(40) }],
      [502, { error: { code: "gh_failed", message: "gh isn't logged in to GitHub" } }],
    );
    const header = await screen.findByTestId("pr-header");
    await userEvent.setup().click(within(header).getByRole("button", { name: "Refresh" }));
    await waitFor(() =>
      expect(error).toHaveBeenCalledWith("Couldn't refresh the PR: gh isn't logged in to GitHub"),
    );
    expect(header).toHaveTextContent("Outdated ·");
  });

  it("keeps the pinned diff when the review queries are invalidated", async () => {
    const { calls, queryClient } = await renderTab();
    await fileRow("a.ts");
    await act(() => queryClient.invalidateQueries({ queryKey: queryKeys.review("a1") }));
    expect(diffSearches(calls)).toHaveLength(1);
  });

  it("re-pins the PR with the pane's Refresh, not Outdated, showing its new state", async () => {
    const { calls, registry } = await renderTab();
    await fileRow("a.ts");
    await userEvent.setup().click(screen.getByRole("button", { name: "Refresh" }));
    await waitFor(() =>
      expect(calls.filter((call) => call.method === "POST").map((call) => call.url)).toEqual([
        "/api/agents/a1/prs/12/refresh",
      ]),
    );
    // The server's `prs` frame with the re-fetched state.
    act(() => registry.live.setState({ prs: { [SESSION]: [{ ...PR, state: "merged" }] } }));
    expect(screen.getByTestId("pr-header")).toHaveTextContent("Merged");
  });

  it("shows the not-a-repo state when the folder isn't a git repository", async () => {
    await renderTab([PR], undefined, () => [
      404,
      { error: { code: "not_a_git_repo", message: "Not a git repository" } },
    ]);
    expect(await screen.findByText("This project isn't a git repository.")).toBeInTheDocument();
    expect(screen.getByTestId("pr-header")).toHaveTextContent("#12 Speed up the parser");
    expect(screen.queryByRole("button", { name: "Retry" })).toBeNull();
  });

  it("shows why the diff failed, with a Retry that refetches it", async () => {
    let answer: [number, unknown] = [
      404,
      { error: { code: "pr_not_found", message: "PR #12 isn't open" } },
    ];
    const { calls } = await renderTab([PR], undefined, () => answer);
    expect(
      await screen.findByText("Couldn't load the diff: PR #12 isn't open"),
    ).toBeInTheDocument();
    expect(diffSearches(calls)).toEqual(["?pr=12"]);
    answer = DIFF;
    await userEvent.setup().click(screen.getByRole("button", { name: "Retry" }));
    expect(await fileRow("a.ts")).toBeInTheDocument();
    expect(diffSearches(calls)).toEqual(["?pr=12", "?pr=12"]);
  });

  it("names the PR's commits in references: its head isn't on disk", async () => {
    stubMatchMedia((query) => query === DESKTOP_QUERY);
    await renderTab();
    const row = await fileRow("a.ts");
    await tap(row, "new", 2);
    expect(useDrafts.getState().drafts.a1?.text).toBe("@bbbbbbb:./a.ts:2 ");
    useDrafts.setState({ drafts: {} });
    await tap(row, "old", 2);
    expect(useDrafts.getState().drafts.a1?.text).toBe("@aaaaaaa:./a.ts:2 ");
  });

  it("switches between PR tabs, each with its own diff", async () => {
    const { calls } = await renderTab([PR, makePr({ number: 7, title: "Other", body: "" })]);
    await fileRow("a.ts");
    await userEvent.setup().click(screen.getByRole("tab", { name: "#7" }));
    expect(await screen.findByText("No description")).toBeInTheDocument();
    await waitFor(() => expect(diffSearches(calls)).toEqual(["?pr=12", "?pr=7"]));
  });

  it("falls back to Changes once the PR closes elsewhere", async () => {
    const { registry } = await renderTab();
    await fileRow("a.ts");
    act(() => registry.live.setState({ prs: {} }));
    expect(screen.getByRole("tab", { name: "Changes" })).toHaveAttribute("aria-selected", "true");
    expect(screen.queryByTestId("pr-header")).toBeNull();
  });
});
