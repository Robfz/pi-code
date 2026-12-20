import { appendFileSync } from "node:fs";
import { join } from "node:path";
import type { Locator, Page } from "@playwright/test";
import { expect, test } from "../harness/test.ts";
import { composer, openReviewPane, reviewToggle, sendPrompt, sidebar } from "../harness/ui.ts";

/** Lines the test appends to the default project's 12-line `src/app.ts`, as pi's edit would. */
function editApp(cwd: string): void {
  appendFileSync(join(cwd, "src/app.ts"), "export const line13 = 13;\nexport const line14 = 14;\n");
}

/** The git status refresh runs a couple of seconds after a turn ends. */
const GIT_REFRESH = { timeout: 15_000 };

/** A new-side line number of a file's diff (split and unified views mark it differently). */
function newLine(file: Locator, line: number): Locator {
  return file
    .locator(`[data-line-new-num="${line}"], .diff-line-new-num [data-line-num="${line}"]`)
    .first();
}

function changedApp(page: Page): Locator {
  return page.locator('[data-testid="diff-file"][data-path="src/app.ts"]');
}

test("desktop: the review pane updates after a turn and adds selected lines to the composer", async ({
  app,
  page,
}, testInfo) => {
  test.skip(testInfo.project.name !== "desktop", "the review pane is desktop-only");
  const conversation = await app.conversation({ kind: "short-answer", speed: 1 });
  await app.open(conversation);

  const pane = await openReviewPane(page);
  await expect(pane.getByText("The working tree is clean.")).toBeVisible();

  editApp(conversation.cwd);
  await sendPrompt(page, conversation.prompt);
  await expect(page.getByTestId("live-turn")).toBeVisible();
  await app.waitForRunEnd(conversation);

  const file = changedApp(page);
  await expect(file).toBeVisible(GIT_REFRESH);
  await expect(pane).toBeVisible();
  // The toggle counts the changed files the pane has loaded.
  const toggle = reviewToggle(page);
  await expect(toggle).toHaveAccessibleName("Review, 1 changed file");
  await expect(toggle).toHaveAttribute("aria-pressed", "true");

  await newLine(file, 13).click();
  // One line, not a range.
  await expect(composer(page)).toHaveValue(/@src\/app\.ts:13(?![-\d])/);
});

for (const viewport of [
  { width: 1280, height: 800 },
  { width: 1920, height: 1080 },
]) {
  test(`desktop: at ${viewport.width}px the conversation keeps its width and the pane takes the strip's room`, async ({
    app,
    page,
  }, testInfo) => {
    test.skip(testInfo.project.name !== "desktop", "the review pane is desktop-only");
    await page.setViewportSize(viewport);
    const conversation = await app.conversation({ kind: "history" });
    await app.open(conversation);
    const pane = await openReviewPane(page);
    const main = page.getByTestId("conversation-column");
    const width = async (panel: Locator) => (await panel.boundingBox())?.width;

    // Beside the docked sidebar (280px), the room less the 8px gaps splits equally.
    const half = (viewport.width - 280 - 16) / 2;
    await expect(sidebar(page)).toBeVisible();
    expect(await width(main)).toBe(half);
    expect(await width(pane)).toBe(half);

    // Beside the 52px strip the pane takes the freed 228px.
    await page.getByRole("button", { name: "Toggle sidebar" }).click();
    await expect(sidebar(page)).toBeHidden();
    expect(await width(main)).toBe(half);
    expect(await width(pane)).toBe(half + 228);
  });
}

test("mobile: the session sheet opens the review page, which adds a line range to the composer", async ({
  app,
  page,
}, testInfo) => {
  test.skip(testInfo.project.name !== "mobile", "desktop has the review pane instead");
  const conversation = await app.conversation({ kind: "short-answer" });
  await app.open(conversation);
  editApp(conversation.cwd);
  await sendPrompt(page, conversation.prompt);
  await app.waitForRunEnd(conversation);

  await page.getByRole("button", { name: "Session menu", exact: true }).click();
  const sheet = page.getByTestId("session-sheet");
  await expect(sheet.getByRole("img", { name: "uncommitted changes" })).toBeVisible(GIT_REFRESH);
  await sheet.getByRole("button", { name: "Review changes" }).click();
  await expect(page).toHaveURL(`/agents/${conversation.id}/diff`);
  await expect(sheet).toBeHidden();
  const file = changedApp(page);
  await expect(file).toBeVisible(GIT_REFRESH);

  // The diff selects on mouse events, which Playwright's `click` sends on touch devices too.
  await newLine(file, 13).click();
  const bar = page.getByRole("toolbar", { name: "Line selection" });
  await expect(bar).toContainText("Tap the last line");
  await newLine(file, 14).click();
  await expect(bar).toContainText("@src/app.ts:13-14");
  await bar.getByRole("button", { name: "Add to chat" }).click();

  await expect(page).toHaveURL(`/agents/${conversation.id}`);
  await expect(composer(page)).toHaveValue(/@src\/app\.ts:13-14\b/);
});

test("desktop: the Files tab's viewer shows one line-number column, the changes diff two", async ({
  app,
  page,
}, testInfo) => {
  test.skip(testInfo.project.name !== "desktop", "the review pane is desktop-only");
  const conversation = await app.conversation({ kind: "short-answer" });
  await app.open(conversation);
  editApp(conversation.cwd);
  await sendPrompt(page, conversation.prompt);
  await app.waitForRunEnd(conversation);

  const pane = await openReviewPane(page);
  const file = changedApp(page);
  // The cascade (the library's stylesheet is unlayered) only shows in a real browser.
  await expect(file.locator("[data-line-old-num]").first()).toBeVisible(GIT_REFRESH);
  await expect(file.locator("[data-line-old-num]").first()).not.toHaveCSS("display", "none");

  await pane.getByRole("tab", { name: "Files" }).click();
  await pane.getByRole("combobox", { name: "Search files" }).fill("app.ts");
  await pane.getByRole("option", { name: /app\.ts/ }).click();
  const viewer = pane.locator(".diff-single-number");
  await expect(newLine(viewer, 14)).toBeVisible();
  await expect(viewer.locator("[data-line-old-num]").first()).toHaveCSS("display", "none");
  await expect(viewer.locator("[data-line-old-num] + span").first()).toHaveCSS("display", "none");
});
