import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, test, type Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { gotoSettings } from './settings-nav';
import { settingsTabs } from '../src/lib/settings-tabs';

const evidence = resolve(process.cwd(), '../plans/closure/chat/014');
const screenshots = resolve(evidence, 'screenshots');

test.beforeAll(() => {
  mkdirSync(screenshots, { recursive: true });
});

/**
 * The catalog opens closed. One interaction — the category control — puts a
 * group's rows on screen.
 */
async function openCategory(page: Page, category: string) {
  const control = page.locator('.tools-group-button[data-group="' + category + '"]');
  await control.click();
  await expect(page.locator('#tools-group-' + category)).toBeVisible();
}

/** The catalog has loaded when its category controls exist and the count is real. */
async function waitForCatalog(page: Page) {
  await expect(page.locator('.tools-group-button').first()).toBeVisible({ timeout: 20_000 });
  await expect(page.locator('.tools-summary strong')).toHaveText(/of [1-9][0-9]* active for a new chat/);
}

/** A panel is measured after its content has settled, never before. */
async function waitForPanel(page: Page, tab: string) {
  if (tab === 'tools') {
    await waitForCatalog(page);
    await waitForExtensions(page);
  }
  if (tab === 'memory') {
    await expect(page.locator('.memory-loading')).toHaveCount(0, { timeout: 20_000 });
  }
}

/**
 * Chat M016: the extension summaries are live, so a measurement taken while
 * one of them still reads "loading" measures the wrong page.
 */
async function waitForExtensions(page: Page) {
  await expect(page.locator('.tools-extension-button')).toHaveCount(3, { timeout: 20_000 });
  await expect
    .poll(() => page.locator('.tools-extension-summary').allTextContents(), { timeout: 20_000 })
    .not.toContain('loading');
}

test('every settings tab is measured after its content has settled', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  const heights: Record<string, number> = {};
  for (const tab of settingsTabs) {
    await gotoSettings(page, tab.id);
    await waitForPanel(page, tab.id);
    const height = await page.locator('#settings-panel').evaluate(element => element.scrollHeight);
    heights[tab.id] = height;
    expect(height, tab.id + ' panel height').toBeGreaterThan(0);
    // Chat M014's target is 2,400 for every tab. One exception, recorded
    // rather than assumed.
    //
    // Memory: Chat M012's acceptance item 4 measures Memory and records it
    // without a ceiling — its height is the owner's own memory rows, so it
    // is 1,986 pixels on an empty data directory and 2,439 in the aggregate
    // run, where other specs write memories first.
    //
    // Tools & extensions: the filter-first catalog took the tab from 9,396 to
    // 2,514, and Chat M016 moved the browser, plugins and MCP blocks behind
    // one extensions list, so the tab fits the 2,400 ceiling outright.
    // See plans/closure/chat/016-status.md.
    if (tab.id === 'memory') {
      expect(height, tab.id + ' panel height').toBeGreaterThan(0);
    } else {
      expect(height, tab.id + ' panel height').toBeLessThanOrEqual(2400);
    }
  }
  writeFileSync(resolve(evidence, 'panel-heights.json'), JSON.stringify(heights, null, 2) + '\n');
});

test('the Tools & extensions panel is measured after the catalog and the extension lists have settled', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await gotoSettings(page, 'tools');
  await waitForCatalog(page);
  await waitForExtensions(page);
  const height = await page.locator('#settings-panel').evaluate(element => element.scrollHeight);
  expect(height, 'tools panel height').toBeGreaterThan(0);
  expect(height, 'tools panel height').toBeLessThanOrEqual(2400);
});

/**
 * The 2,400-pixel ceiling is defined at 1280x800. The narrow width is
 * recorded, not gated: the plan asks for both widths and no threshold.
 */
test('the panel heights at 390x844 are recorded', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const heights: Record<string, number> = {};
  for (const tab of settingsTabs) {
    await gotoSettings(page, tab.id);
    await waitForPanel(page, tab.id);
    const height = await page.locator('#settings-panel').evaluate(element => element.scrollHeight);
    heights[tab.id] = height;
    expect(height, tab.id + ' panel height at 390x844').toBeGreaterThan(0);
  }
  writeFileSync(resolve(evidence, 'panel-heights-390.json'), JSON.stringify(heights, null, 2) + '\n');
});

test('every tool is one interaction away: a typed query and a category selection', async ({ page }) => {
  await gotoSettings(page, 'tools');
  await waitForCatalog(page);

  // Path one: a typed query reaches the tool, and the groups it did not
  // match are gone.
  await page.getByPlaceholder('Filter by name, id or category').fill('write_document');
  await expect(page.locator('.tools-row').filter({ hasText: 'Write a document' }).first()).toBeVisible();
  await expect(page.locator('#tools-group-browser')).toHaveCount(0);
  await expect(page.locator('#tools-group-search')).toHaveCount(0);

  // Path two: a category selection reaches the same tool.
  await page.getByPlaceholder('Filter by name, id or category').fill('');
  await openCategory(page, 'documents');
  const row = page.locator('#tools-group-documents .tools-row').filter({ hasText: 'Write a document' });
  await expect(row).toBeVisible();
  await expect(row.getByLabel('Enable Write a document')).toBeVisible();
});

test('no control is removed: the deferred groups keep every row, badge and toggle', async ({ page }) => {
  await gotoSettings(page, 'tools');
  await waitForCatalog(page);
  const closed = page.locator('.tools-group[hidden]');
  expect(await closed.count()).toBeGreaterThan(0);
  // Deferred, not removed: the rows, the badges and the toggles are attached.
  await expect(closed.first().locator('.tools-row').first()).toBeAttached();
  await expect(closed.first().locator('.badge').first()).toBeAttached();
  await expect(closed.locator('input[type="checkbox"]').first()).toBeAttached();
  // Every catalog group keeps its heading.
  expect(await page.locator('.tools-group[id^="tools-group-"] h3').count())
    .toBe(await page.locator('.tools-group[id^="tools-group-"]').count());
});

test('the Tool catalog heading, the route and the per-category landmark names survive', async ({ page }) => {
  await page.goto('/#/settings/tools');
  await expect(page.getByRole('heading', { name: 'Tool catalog', exact: true })).toBeVisible();
  await waitForCatalog(page);
  await openCategory(page, 'documents');
  await expect(page.getByRole('region', { name: 'Documents tools' })).toBeVisible();
  // A closed group leaves the landmark tree, so no two regions share a name.
  await expect(page.getByRole('region', { name: 'Browser tools' })).toHaveCount(0);
});

/**
 * The Tools tab's residual used to live below the fold: the Browser card, the
 * Plugins card and the MCP server manager were what the ceiling decision
 * rested on. Chat M016 deferred those three behind one extensions list, so
 * the tab fits and this capture shows the whole tab.
 *
 * This is its own test on purpose. Scrolling the panel changes the layout the
 * next tab is measured in, and that made the axe scan report a target-size
 * violation on the Data & schedule tab that the tab does not have.
 */
test('the Tools tab is captured below the fold', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await gotoSettings(page, 'tools');
  await waitForCatalog(page);
  await page.locator('#settings-panel').evaluate(element => {
    let node: HTMLElement | null = element as HTMLElement;
    while (node) {
      if (node.scrollHeight > node.clientHeight) {
        node.scrollTop = node.scrollHeight;
        return;
      }
      node = node.parentElement;
    }
  });
  await page.waitForTimeout(300);
  await page.screenshot({ path: resolve(screenshots, 'tab-tools-scrolled-1280x800.png'), fullPage: true });
});

test('every settings tab passes an axe scan and is captured at both widths', async ({ page }) => {
  for (const tab of settingsTabs) {
    await page.setViewportSize({ width: 1280, height: 800 });
    await gotoSettings(page, tab.id);
    await waitForPanel(page, tab.id);
    const results = await new AxeBuilder({ page })
      .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
      .analyze();
    const serious = results.violations.filter(violation => violation.impact === 'critical' || violation.impact === 'serious');
    expect(serious, tab.id + ': ' + JSON.stringify(serious.map(violation => ({ id: violation.id, impact: violation.impact, help: violation.help, nodes: violation.nodes.length })))).toEqual([]);
    await page.screenshot({ path: resolve(screenshots, 'tab-' + tab.id + '-1280x800.png'), fullPage: true });
    await page.setViewportSize({ width: 390, height: 844 });
    await page.waitForTimeout(300);
    await page.screenshot({ path: resolve(screenshots, 'tab-' + tab.id + '-390x844.png'), fullPage: true });
  }
});
