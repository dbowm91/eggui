import { mkdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { gotoSettings } from './settings-nav';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/tools/007');

async function resetTools(request: APIRequestContext) {
  const response = await request.post('/api/v1/tools/reset', { headers });
  expect(response.status()).toBe(200);
}

/** Chat M014: the catalog opens closed, so a category control is one
 * interaction away from the rows it holds. */
async function openCategory(page: Page, category: string) {
  await page.locator('.tools-group-button[data-group="' + category + '"]').click();
  await expect(page.locator('#tools-group-' + category)).toBeVisible();
}

/** The round-1 sentence, with whitespace collapsed so it compares across viewports. */
async function roundOne(page: Page): Promise<string> {
  return (await page.locator('.tools-surface').innerText()).replace(/\s+/g, ' ').trim();
}

function row(page: Page, category: string, text: string) {
  return page.locator('#tools-group-' + category + ' .tools-row').filter({ hasText: text }).first();
}

test.describe.configure({ mode: 'serial' });

test.beforeAll(() => {
  mkdirSync(evidence, { recursive: true });
});

test.beforeEach(async ({ request }) => {
  await resetTools(request);
});

// This spec shares its data directory with every other one.
test.afterAll(async ({ request }) => {
  await resetTools(request);
});

/**
 * Tools M007's browser gate (ADR-0038): the page says which tools a new chat is
 * given without asking, and every row says whether it is one of them.
 */
test('the page says what a new chat starts with, at 1280 and 390', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await gotoSettings(page, 'tools');
  await expect(page.getByRole('heading', { name: 'Tool catalog', exact: true })).toBeVisible();

  const summary = page.locator('.tools-summary');
  await expect(summary).toContainText('active for a new chat');
  const surface = summary.locator('.tools-surface');
  await expect(surface).toContainText('starts with');
  await expect(surface).toContainText('tool_search');
  await expect(surface).toContainText('Tool definitions:');

  // The discovery tool is core: it is in every round, or nothing could be loaded.
  await openCategory(page, 'search');
  const core = row(page, 'search', 'tool_search').locator('.badge[data-tier="core"]');
  await expect(core).toHaveText('core');
  await expect(core).toHaveClass(/badge--success/);

  // A capability tool is not: it is loaded on request, and it looks different.
  await openCategory(page, 'documents');
  const discoverable = row(page, 'documents', 'write_document').locator(
    '.badge[data-tier="discoverable"]'
  );
  await expect(discoverable).toHaveText('on request');
  await expect(discoverable).not.toHaveClass(/badge--success/);
  await page.screenshot({
    path: resolve(evidence, 'm007-tools-1280.png'),
    fullPage: true,
    animations: 'disabled'
  });

  // The app scrolls inside its own shell, so the sentence and the rows are two
  // captures at 390 rather than one.
  await page.setViewportSize({ width: 390, height: 844 });
  await page.reload();
  await gotoSettings(page, 'tools');
  await expect(page.locator('.tools-summary .tools-surface')).toContainText('starts with');
  await page.screenshot({
    path: resolve(evidence, 'm007-tools-390.png'),
    animations: 'disabled'
  });

  await openCategory(page, 'documents');
  await expect(
    row(page, 'documents', 'write_document').locator('.badge[data-tier="discoverable"]')
  ).toBeVisible();
  await page.screenshot({
    path: resolve(evidence, 'm007-tools-390-tier.png'),
    animations: 'disabled'
  });
});

/**
 * The tier is not a label on a page: it is what a run is given. Switching off a
 * discoverable tool cannot change round 1, and switching off a core tool must.
 */
test('a discoverable toggle leaves round 1 alone and a core toggle shrinks it', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await gotoSettings(page, 'tools');
  const before = await roundOne(page);

  await openCategory(page, 'documents');
  const write = row(page, 'documents', 'write_document');
  const writeToggle = write.getByLabel('Enable Write a document');
  await expect(writeToggle).toBeChecked();
  await writeToggle.click();
  await expect(write).toContainText('Off');

  // Reload, because the figure is the server's measurement of a new chat and
  // the page reads it on load.
  await page.reload();
  await gotoSettings(page, 'tools');
  expect(await roundOne(page)).toBe(before);

  // A core tool is round 1, so switching it off makes the round smaller.
  await openCategory(page, 'questions');
  const ask = row(page, 'questions', 'ask_question');
  const askToggle = ask.getByLabel('Enable Ask the owner');
  await expect(askToggle).toBeChecked();
  await askToggle.click();
  await expect(ask).toContainText('Off');
  await page.reload();
  await gotoSettings(page, 'tools');
  const afterCore = await roundOne(page);
  expect(afterCore).not.toBe(before);
  await expect(page.locator('.tools-surface')).toContainText('Tool definitions:');
});
