import { existsSync } from "node:fs";
import type { Page } from "@playwright/test";
import { HISTORY, SHORT_ANSWER } from "../harness/fixtures/generate.ts";
import { expect, test } from "../harness/test.ts";
import {
  activeRow,
  composer,
  folderConversation,
  folderRow,
  inboxRow,
  sendPrompt,
  sidebar,
} from "../harness/ui.ts";

/** A conversation tab strip, which neither shell's header has. */
const tabStrip = (page: Page) => page.getByRole("navigation", { name: "Conversation tabs" });

/** The conversation id in the page's URL (`/agents/<id>`). */
function agentIdOf(page: Page): string {
  const id = /\/agents\/([^/?#]+)$/.exec(new URL(page.url()).pathname)?.[1];
  if (id === undefined) throw new Error(`not on a conversation: ${page.url()}`);
  return id;
}

/** The `history` reply's last sentence (the rest is rendered markdown). */
const HISTORY_END = HISTORY.text.slice(HISTORY.text.lastIndexOf("\n") + 1);

/** Waits for the conversation screen to show `prompt` answered with `reply` (a text it contains). */
async function expectTranscript(page: Page, prompt: string, reply: string): Promise<void> {
  await expect(page).toHaveURL(/\/agents\/[^/]+$/);
  await expect(page.getByTestId("user-message")).toHaveText(prompt);
  await expect(page.getByTestId("assistant-text")).toContainText(reply);
}

/** Starts a conversation in `cwd` from the open project picker, titled `title`. */
async function startIn(page: Page, cwd: string, title = "New conversation"): Promise<void> {
  const sheet = page.getByRole("dialog", { name: title });
  await sheet.getByRole("textbox", { name: "Folder path" }).fill(cwd);
  await sheet.getByRole("button", { name: "Start", exact: true }).click();
  await expect(sheet).toBeHidden();
}

test("desktop: a folder's rows open, switch, follow and delete its conversations", async ({
  app,
  page,
}, testInfo) => {
  test.skip(testInfo.project.name !== "desktop", "the docked sidebar is desktop-only");
  const first = app.seedSession();
  const second = app.seedSession();
  // Replayed at half its pace, so its Working status lasts long enough to observe.
  const fresh = app.project({ kind: "short-answer", speed: 0.5 });

  await page.goto("/");
  const row = (project: { name: string; prompt: string }) =>
    folderConversation(page, project, project.prompt);
  const opener = (project: { name: string; prompt: string }) =>
    row(project).locator("a, button").first();
  // Each plain folder lists its conversations; there is no tab strip.
  await expect(folderRow(page, first)).toBeVisible();
  await expect(row(first)).toBeVisible();
  await expect(row(second)).toBeVisible();

  // The search button opens the command palette, which finds conversations as you type; Escape
  // closes it.
  await sidebar(page).getByRole("button", { name: "Search", exact: true }).click();
  const palette = page.getByRole("dialog", { name: "Search or jump" });
  await palette.getByRole("combobox", { name: "Search or jump" }).fill(first.prompt);
  const found = palette.getByRole("group", { name: "Conversations" }).getByRole("option");
  await expect(found.filter({ hasText: first.prompt })).toBeVisible();
  await expect(found.filter({ hasText: second.prompt })).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(palette).toBeHidden();

  /** A live agent's link, under Active. */
  const link = (agentId: string) => activeRow(page, agentId).getByRole("link");
  // A session's row resumes it; running, it shows under Active too, marked current in both
  // places.
  await opener(first).click();
  await expectTranscript(page, first.prompt, HISTORY_END);
  const firstId = agentIdOf(page);
  await expect(tabStrip(page)).toHaveCount(0);
  await expect(link(firstId)).toHaveAttribute("aria-current", "page");
  await expect(opener(first)).toHaveAttribute("aria-current", "page");
  await expect(folderRow(page, first)).toBeVisible();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(first.prompt);

  await opener(second).click();
  await expectTranscript(page, second.prompt, HISTORY_END);
  const secondId = agentIdOf(page);
  expect(secondId).not.toBe(firstId);
  await expect(link(secondId)).toHaveAttribute("aria-current", "page");
  await expect(link(firstId)).not.toHaveAttribute("aria-current", "page");

  // Both run now: a row links to its conversation.
  await link(firstId).click();
  await expect(page).toHaveURL(`/agents/${firstId}`);
  await expectTranscript(page, first.prompt, HISTORY_END);
  await expect(link(firstId)).toHaveAttribute("aria-current", "page");

  // New conversation: the project picker starts a conversation there.
  await sidebar(page).getByRole("button", { name: "New conversation", exact: true }).click();
  await startIn(page, fresh.cwd);
  await expect(page).toHaveURL(/\/agents\/[^/]+$/);
  const freshId = agentIdOf(page);
  expect(freshId).not.toBe(firstId);
  await expect(composer(page)).toBeEnabled();
  await sendPrompt(page, fresh.prompt);
  await expect(activeRow(page, freshId).getByRole("img", { name: "Working" })).toBeVisible();
  // A filter chip keeps its rows; tapped again, it returns to All.
  const filters = sidebar(page).getByRole("group", { name: "Filter" });
  await filters.getByRole("button", { name: /^Working, / }).click();
  await expect(activeRow(page, freshId)).toBeVisible();
  await expect(activeRow(page, firstId)).toHaveCount(0);
  await filters.getByRole("button", { name: /^Working, / }).click();
  await expect(activeRow(page, firstId)).toBeVisible();
  await expectTranscript(page, fresh.prompt, SHORT_ANSWER.text);
  // Seen while it finished: Idle, not Finished.
  await expect(activeRow(page, freshId).getByRole("img", { name: "Idle" })).toBeVisible();

  // A session written by another pi shows up through the catalog watcher.
  const added = app.seedSession();
  await expect(row(added)).toBeVisible();

  // A row's × deletes after confirming; the folder stays on screen with no conversation open.
  await link(secondId).click();
  await expect(page).toHaveURL(`/agents/${secondId}`);
  await activeRow(page, secondId)
    .getByRole("button", { name: `Delete ${second.prompt} (${second.name})`, exact: true })
    .click();
  const confirm = page.getByRole("dialog", { name: `Delete ${second.prompt}?` });
  await confirm.getByRole("button", { name: "Delete", exact: true }).click();
  await expect.poll(() => existsSync(second.sessionFile)).toBe(false);
  await expect(page).toHaveURL(/\/folder\?cwd=/);
  await expect(page.getByText(`No conversation open in ${second.name}`)).toBeVisible();
  await expect(folderRow(page, second)).toHaveCount(0);
  await expect(activeRow(page, firstId)).toHaveCount(1);
});

test("mobile: the inbox, the sessions list and the session sheet open, switch and follow conversations", async ({
  app,
  page,
}, testInfo) => {
  test.skip(testInfo.project.name !== "mobile", "desktop has the sidebar instead");
  const first = app.seedSession();
  const second = app.seedSession();
  const fresh = app.project({ kind: "short-answer" });

  const inbox = page.getByRole("heading", { name: "Inbox", level: 1 });
  const back = page.getByRole("button", { name: "Back", exact: true });
  const sessions = page.getByRole("list", { name: "Sessions" });

  await page.goto("/");
  await expect(inbox).toBeVisible();
  // Past sessions are listed under their folders; a row resumes its session.
  const firstRow = page.getByRole("region", { name: first.name }).getByTestId("inbox-row");
  await expect(firstRow).toContainText(first.prompt);
  await inboxRow(page, first.prompt).getByRole("button").click();
  await expectTranscript(page, first.prompt, HISTORY_END);
  const firstId = agentIdOf(page);
  // The phone header: no tab strip, no conversations sheet.
  await expect(tabStrip(page)).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Conversations", exact: true })).toHaveCount(0);

  // Back returns to the inbox, where the row now links to the running conversation.
  await back.click();
  await expect(inbox).toBeVisible();
  await expect(inboxRow(page, first.prompt).getByRole("link")).toHaveAttribute(
    "href",
    `/agents/${firstId}`,
  );

  // Search is the sessions list.
  await page.getByRole("link", { name: "Search", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Sessions", level: 1 })).toBeVisible();
  await page.getByRole("combobox", { name: "Project" }).selectOption(second.cwd);
  await expect(sessions.getByTestId("session-row")).toHaveCount(1);
  await sessions.getByTestId("session-row").click();
  await expectTranscript(page, second.prompt, HISTORY_END);
  const secondId = agentIdOf(page);
  expect(secondId).not.toBe(firstId);
  // Back walks the history back rather than pushing: the filtered and the whole sessions list,
  // then the inbox.
  await back.click();
  await expect(page).toHaveURL(/\/sessions\?cwd=/);
  await back.click();
  await expect(page).toHaveURL(/\/sessions$/);
  await back.click();
  await expect(inbox).toBeVisible();
  await expect(page).toHaveURL("/");

  // New conversation: the folder picker.
  await page.getByRole("button", { name: "New conversation", exact: true }).click();
  await startIn(page, fresh.cwd);
  await expect(page).toHaveURL(/\/agents\/[^/]+$/);
  const freshId = agentIdOf(page);
  await expect(composer(page)).toBeEnabled();
  await sendPrompt(page, fresh.prompt);
  await expectTranscript(page, fresh.prompt, SHORT_ANSWER.text);

  // The session sheet; system back closes it and stays on the conversation.
  await page.getByRole("button", { name: "Session menu", exact: true }).click();
  const sheet = page.getByTestId("session-sheet");
  await expect(sheet).toBeVisible();
  await page.goBack();
  await expect(sheet).toBeHidden();
  await expect(page).toHaveURL(`/agents/${freshId}`);

  await back.click();
  await expect(inbox).toBeVisible();
  for (const id of [firstId, secondId, freshId]) {
    await expect(page.locator(`a[href="/agents/${id}"]`)).toBeVisible();
  }

  // A session written by another pi shows up in the inbox; the sessions list's × deletes it.
  const added = app.seedSession();
  await expect(inboxRow(page, added.prompt)).toBeVisible();
  await page.getByRole("link", { name: "Search", exact: true }).click();
  const folder = (project: { name: string }) =>
    sessions.getByRole("group", { name: project.name, exact: true });
  await expect(folder(first).getByTestId("session-row")).toContainText("Idle");
  await folder(added)
    .getByRole("button", { name: `Delete ${added.prompt} (${added.name})`, exact: true })
    .click();
  await page
    .getByRole("dialog", { name: `Delete ${added.prompt}?` })
    .getByRole("button", { name: "Delete", exact: true })
    .click();
  await expect.poll(() => existsSync(added.sessionFile)).toBe(false);
  await expect(folder(added)).toHaveCount(0);

  // The session sheet deletes the conversation on screen after confirming.
  await back.click();
  await inboxRow(page, second.prompt).getByRole("link").click();
  await expectTranscript(page, second.prompt, HISTORY_END);
  await page.getByRole("button", { name: "Session menu", exact: true }).click();
  await sheet.getByRole("button", { name: "Delete conversation" }).click();
  await page
    .getByRole("dialog", { name: `Delete ${second.prompt}?` })
    .getByRole("button", { name: "Delete", exact: true })
    .click();
  await expect.poll(() => existsSync(second.sessionFile)).toBe(false);
  await expect(page.getByText(`No conversation open in ${second.name}`)).toBeVisible();
});
