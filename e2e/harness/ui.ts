/** Page-level helpers over the app's DOM. */
import { expect, type Locator, type Page } from "@playwright/test";

/** What a transcript shows, for comparing two renderings of the same conversation. */
export interface TranscriptDigest {
  /** `textContent` of each user message. */
  user: string[];
  /** `textContent` of each assistant text block. */
  assistant: string[];
  /** The language of each fenced code block. */
  codeBlocks: string[];
  /** Clickable line references (code-ref chips), in order. */
  refs: string[];
  /** Tool rows currently in the DOM (collapsed exploration groups hide theirs). */
  tools: { tool: string; status: string }[];
}

/** Within this many pixels of the bottom counts as pinned (the app's own threshold is looser). */
const PINNED_SLACK_PX = 80;

export function composer(page: Page): Locator {
  return page.getByRole("textbox", { name: "Message" });
}

/**
 * Fills the composer and clicks Send. Never Enter: on touch devices Enter inserts a newline.
 */
export async function sendPrompt(page: Page, text: string): Promise<void> {
  await composer(page).fill(text);
  await page.getByRole("button", { name: "Send", exact: true }).click();
}

/** Whether the transcript's scroll container is scrolled to (near) its bottom. */
export function isPinned(page: Page): Promise<boolean> {
  return page.getByTestId("transcript-scroll").evaluate((el, slack) => {
    return el.scrollHeight - el.scrollTop - el.clientHeight < slack;
  }, PINNED_SLACK_PX);
}

/**
 * Desktop: opens the review pane from the conversation header's side-pane toggle, on its stored
 * tab (Changes by default); returns the pane.
 */
export async function openReviewPane(page: Page): Promise<Locator> {
  await page.getByRole("button", { name: /^Toggle side pane/ }).click();
  const pane = page.getByRole("complementary", { name: "Review" });
  await expect(pane).toBeVisible();
  return pane;
}

/** The docked sidebar (desktop). */
export function sidebar(page: Page): Locator {
  return page.getByRole("navigation", { name: "Conversations" });
}

/** The sidebar tree's row of a project's folder (each test project has a unique basename). */
export function folderRow(page: Page, project: { name: string }): Locator {
  return sidebar(page)
    .getByRole("list", { name: "Folders" })
    .getByTestId("sidebar-folder")
    .filter({
      has: page
        .getByTestId("sidebar-folder-label")
        .and(page.getByText(project.name, { exact: true })),
    });
}

/** A plain folder's conversation row titled `title`, in the sidebar tree. */
export function folderConversation(page: Page, project: { name: string }, title: string): Locator {
  const header = page.getByTestId("sidebar-folder").filter({
    has: page
      .getByTestId("sidebar-folder-label")
      .and(page.getByText(project.name, { exact: true })),
  });
  return sidebar(page)
    .getByRole("list", { name: "Folders" })
    .getByTestId("sidebar-group")
    .filter({ has: header })
    .getByTestId("sidebar-row")
    .filter({
      has: page.getByTestId("sidebar-row-title").and(page.getByText(title, { exact: true })),
    });
}

/** The sidebar tree's row of a live agent, under its plain folder. */
export function treeRow(page: Page, agentId: string): Locator {
  return sidebar(page)
    .getByRole("list", { name: "Folders" })
    .getByTestId("sidebar-row")
    .filter({ has: page.locator(`a[href="/agents/${agentId}"]`) });
}

/** The sidebar's Active row of a live agent. */
export function activeRow(page: Page, agentId: string): Locator {
  return sidebar(page)
    .getByRole("group", { name: "Active" })
    .getByTestId("sidebar-row")
    .filter({ has: page.locator(`a[href="/agents/${agentId}"]`) });
}

/** The conversation header's tab strip (a checkout's or container's; a plain folder has none). */
export function conversationTabs(page: Page): Locator {
  return page.getByRole("navigation", { name: "Conversation tabs" });
}

/**
 * The connection indicator: in the sidebar's footer on desktop; on phones in the conversation's
 * session sheet, which this opens (close it with Escape).
 */
export async function connectionIndicator(page: Page): Promise<Locator> {
  if ((await sidebar(page).count()) === 0) {
    await page.getByRole("button", { name: "Session menu", exact: true }).click();
    return page.getByTestId("session-sheet").getByTestId("connection");
  }
  return sidebar(page).getByTestId("connection");
}

/** A phone inbox row titled `title`. */
export function inboxRow(page: Page, title: string): Locator {
  return page.getByTestId("inbox-row").filter({
    has: page.getByTestId("conversation-row-title").and(page.getByText(title, { exact: true })),
  });
}

/**
 * `textContent` of each top-level markdown block (heading, paragraph, code block, …) of the last
 * `assistant-text` in `scope`; none when it has none. While a reply streams, every block but the
 * last is finished. Doesn't wait: polls can call it while the element comes and goes.
 */
export function replyBlocks(scope: Locator): Promise<string[]> {
  return scope
    .getByTestId("assistant-text")
    .evaluateAll((els) =>
      [...(els.at(-1)?.firstElementChild?.children ?? [])].map((el) => el.textContent ?? ""),
    );
}

/**
 * The transcript as text and structure, once Shiki has coloured every code block: highlighting
 * is asynchronous (lazy grammar chunks), and must not make two digests of the same transcript
 * differ. `textContent`, not `innerText`: finished turns use `content-visibility: auto`, and
 * off-screen ones have no rendered text. Assistant text leaves out the whitespace between its
 * top-level markdown blocks: Markdown that mounted streaming renders its blocks separately, one
 * that mounted finished as one tree with newlines between them, and neither shows.
 */
export async function transcriptDigest(page: Page): Promise<TranscriptDigest> {
  const transcript = page.getByTestId("transcript");
  await expect(
    transcript.locator('[data-streamdown="code-block"]:not(:has(span[style*="--sdm-c"]))'),
  ).toHaveCount(0);
  return transcript.evaluate((root) => {
    const all = (selector: string) => [...root.querySelectorAll(selector)];
    const text = (el: Element) => el.textContent ?? "";
    const prose = (el: Element) => {
      const copy = el.cloneNode(true) as Element;
      for (const markdown of copy.querySelectorAll(".markdown")) {
        for (const node of [...markdown.childNodes]) {
          if (node.nodeType === Node.TEXT_NODE && node.textContent?.trim() === "") node.remove();
        }
      }
      return text(copy);
    };
    return {
      user: all('[data-testid="user-message"]').map(text),
      assistant: all('[data-testid="assistant-text"]').map(prose),
      codeBlocks: all('[data-streamdown="code-block"]').map(
        (el) => el.getAttribute("data-language") ?? "",
      ),
      refs: all('[data-testid="assistant-text"] [data-code-ref]').map(text),
      tools: all('[data-testid="tool-call"]').map((el) => ({
        tool: el.getAttribute("data-tool") ?? "",
        status: el.getAttribute("data-status") ?? "",
      })),
    };
  });
}
