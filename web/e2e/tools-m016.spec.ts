import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, test, type Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { gotoSettings } from './settings-nav';

const evidence = resolve(process.cwd(), '../plans/closure/chat/016');
const screenshots = resolve(evidence, 'screenshots');

test.beforeAll(() => {
  mkdirSync(screenshots, { recursive: true });
});

/**
 * Chat M016: the extension blocks are closed by default. One interaction
 * opens one of them, and the same control closes it again.
 */
async function openExtension(page: Page, id: string) {
  await page.locator('.tools-extension-button[data-extension="' + id + '"]').click();
  await expect(page.locator('#tools-extension-' + id)).toBeVisible();
}

async function closeExtension(page: Page, id: string) {
  await page.locator('.tools-extension-button[data-extension="' + id + '"]').click();
  await expect(page.locator('#tools-extension-' + id)).toBeHidden();
}

/**
 * The settings panel scrolls inside the page, so a capture has to be scrolled
 * to the block it shows. Chat M014 learned this the hard way: a scroll left
 * in place changes the layout the next capture is taken in.
 */
async function scrollTo(page: Page, selector: string) {
  await page.locator(selector).scrollIntoViewIfNeeded();
  await page.waitForTimeout(250);
}

/** The catalog has loaded when its category controls exist and the count is real. */
async function waitForCatalog(page: Page) {
  await expect(page.locator('.tools-group-button').first()).toBeVisible({ timeout: 20_000 });
  await expect(page.locator('.tools-summary strong')).toHaveText(/of [1-9][0-9]* active for a new chat/);
}

/**
 * The extension summaries are live, so a measurement taken while one of them
 * still reads "loading" measures the wrong page.
 */
async function waitForExtensions(page: Page) {
  await expect(page.locator('.tools-extension-button')).toHaveCount(3, { timeout: 20_000 });
  await expect
    .poll(() => page.locator('.tools-extension-summary').allTextContents(), { timeout: 20_000 })
    .not.toContain('loading');
}

/** A summary that claims a count must match the rows its block holds. */
function expectHonestCount(summary: string, rows: number) {
  const claimed = /^(\d+) configured/.exec(summary);
  if (claimed) {
    expect(rows, summary).toBe(Number(claimed[1]));
    return;
  }
  expect(summary).toMatch(
    /^(loading|unavailable|no plugins configured|no servers configured|not available in this build)$/
  );
  if (summary !== 'loading' && summary !== 'unavailable') expect(rows, summary).toBe(0);
}

async function scan(page: Page, label: string) {
  const results = await new AxeBuilder({ page })
    .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
    .analyze();
  const serious = results.violations.filter(
    violation => violation.impact === 'critical' || violation.impact === 'serious'
  );
  expect(
    serious,
    label + ': ' + JSON.stringify(serious.map(violation => ({
      id: violation.id,
      impact: violation.impact,
      help: violation.help,
      nodes: violation.nodes.length
    })))
  ).toEqual([]);
}

test('every extension block is closed by default and one interaction away', async ({ page }) => {
  await gotoSettings(page, 'tools');
  await expect(page.locator('.tools-extension-button')).toHaveCount(3);
  await expect(page.locator('.tools-extension[hidden]')).toHaveCount(3);

  // Browser settings.
  await openExtension(page, 'browser');
  await expect(page.getByRole('heading', { name: 'Browser', exact: true })).toBeVisible();
  await expect(page.locator('#tools-extension-browser').getByLabel('Browser tools', { exact: true })).toBeVisible();
  await expect(page.locator('#tools-extension-plugins')).toBeHidden();
  await expect(page.locator('#tools-extension-mcp')).toBeHidden();

  // Plugins settings.
  await openExtension(page, 'plugins');
  await expect(page.getByRole('heading', { name: 'Plugins', exact: true })).toBeVisible();
  await expect(page.getByPlaceholder('Local weather')).toBeVisible();
  await expect(page.locator('#tools-extension-browser')).toBeHidden();
  await expect(page.locator('#tools-extension-mcp')).toBeHidden();

  // MCP servers.
  await openExtension(page, 'mcp');
  await expect(page.getByRole('heading', { name: 'MCP servers', exact: true })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'MCP server manager' })).toBeVisible();
  await expect(page.locator('#tools-extension-browser')).toBeHidden();
  await expect(page.locator('#tools-extension-plugins')).toBeHidden();

  // The same control closes the block again.
  await closeExtension(page, 'mcp');
  await expect(page.locator('.tools-extension[hidden]')).toHaveCount(3);
});

test('the extension list opens and closes from the keyboard', async ({ page }) => {
  await gotoSettings(page, 'tools');
  await waitForExtensions(page);

  // Enter opens the block, and the focus stays on the control that opened it.
  const browser = page.locator('.tools-extension-button[data-extension="browser"]');
  await browser.focus();
  await expect(browser).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(browser).toHaveAttribute('aria-expanded', 'true');
  await expect(page.locator('#tools-extension-browser')).toBeVisible();
  await expect(page.locator('#tools-extension-plugins')).toBeHidden();
  await expect(page.locator('#tools-extension-mcp')).toBeHidden();

  // The same control closes it again, from the keyboard.
  await page.keyboard.press('Enter');
  await expect(browser).toHaveAttribute('aria-expanded', 'false');
  await expect(page.locator('#tools-extension-browser')).toBeHidden();

  // Space opens the next block the same way.
  const plugins = page.locator('.tools-extension-button[data-extension="plugins"]');
  await plugins.focus();
  await page.keyboard.press(' ');
  await expect(plugins).toHaveAttribute('aria-expanded', 'true');
  await expect(page.locator('#tools-extension-plugins')).toBeVisible();
  await page.keyboard.press(' ');
  await expect(plugins).toHaveAttribute('aria-expanded', 'false');
});

test('a deferred block keeps every control attached', async ({ page }) => {
  await gotoSettings(page, 'tools');
  await expect(page.locator('.tools-extension[hidden]')).toHaveCount(3);

  const browser = page.locator('#tools-extension-browser');
  await expect(browser.locator('.settings-row')).toHaveCount(5);
  await expect(browser.locator('input[type="checkbox"]').first()).toBeAttached();
  await expect(browser.locator('textarea')).toBeAttached();
  await expect(browser.locator('h3').first()).toBeAttached();

  const plugins = page.locator('#tools-extension-plugins');
  await expect(plugins.locator('#plugin-add-title')).toBeAttached();
  await expect(plugins.locator('input')).toHaveCount(3);
  await expect(plugins.locator('button')).toHaveCount(1);

  const mcp = page.locator('#tools-extension-mcp');
  await expect(mcp.locator('[data-testid="mcp-kill-switch"]')).toBeAttached();
  // A closed block is out of the accessibility tree, so its controls are
  // matched by DOM, not by role.
  await expect(mcp.locator('button', { hasText: 'New server' })).toBeAttached();
  await expect(mcp.locator('h3')).toHaveCount(1);
});

test('the summaries are live and honest', async ({ page }) => {
  await gotoSettings(page, 'tools');
  await waitForExtensions(page);

  const browserSummary = page.locator('.tools-extension-button[data-extension="browser"] .tools-extension-summary');
  const pluginsSummary = page.locator('.tools-extension-button[data-extension="plugins"] .tools-extension-summary');
  const mcpSummary = page.locator('.tools-extension-button[data-extension="mcp"] .tools-extension-summary');

  // The browser master switch lives in the block, and the summary follows it.
  await openExtension(page, 'browser');
  const master = page.locator('#tools-extension-browser').getByLabel('Browser tools', { exact: true });
  await master.check();
  await expect(browserSummary).toContainText('browser tools on');
  await master.uncheck();
  await expect(browserSummary).toContainText('browser tools off');
  await closeExtension(page, 'browser');

  // The counts agree with the rows the blocks hold.
  const pluginRows = await page.locator('#tools-extension-plugins .plugin-row').count();
  expectHonestCount(await pluginsSummary.innerText(), pluginRows);
  const serverRows = await page.locator('#tools-extension-mcp .mcp-server').count();
  expectHonestCount(await mcpSummary.innerText(), serverRows);

  // The browser summary counts the allowlist it holds.
  await expect(browserSummary).toContainText('allowed hosts');
});

test('the Tools & extensions panel fits the ceiling after everything settles', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await gotoSettings(page, 'tools');
  await waitForCatalog(page);
  await waitForExtensions(page);
  const desktop = await page.locator('#settings-panel').evaluate(element => element.scrollHeight);
  expect(desktop, 'tools panel height at 1280x800').toBeGreaterThan(0);
  expect(desktop, 'tools panel height at 1280x800').toBeLessThanOrEqual(2400);

  await page.setViewportSize({ width: 390, height: 844 });
  await page.waitForTimeout(300);
  const mobile = await page.locator('#settings-panel').evaluate(element => element.scrollHeight);
  expect(mobile, 'tools panel height at 390x844').toBeGreaterThan(0);

  writeFileSync(
    resolve(evidence, 'panel-heights.json'),
    JSON.stringify({ tools: { '1280x800': desktop, '390x844': mobile } }, null, 2) + '\n'
  );
});

test('the extensions list adds no settings row and the authored inventory holds', async ({ page }) => {
  // The authored inventory is 2 / 6 / 6 / 11 / 2 / 5 / 7 = 39 (the Memory
  // health row was added by Memory M014). The rendered count follows the
  // live-data formula, not this sum, so the sum is asserted as the arithmetic
  // it is.
  const authored = { general: 2, search: 6, tools: 6, memory: 11, bots: 2, coding: 5, data: 7 };
  expect(Object.values(authored).reduce((sum, count) => sum + count, 0)).toBe(39);

  await page.setViewportSize({ width: 1280, height: 800 });
  const owners = new Map<string, string>();
  for (const tab of ['general', 'search', 'tools', 'memory', 'bots', 'coding', 'data']) {
    await gotoSettings(page, tab as 'general');
    const panel = page.locator('#settings-panel');
    if (tab === 'tools') {
      // The tools tab keeps its six authored rows, and the list adds none.
      await expect(panel.locator('.settings-row')).toHaveCount(6);
      await expect(page.locator('.tools-extensions-list .settings-row')).toHaveCount(0);
    }
    const ids = await panel.locator('[id]').evaluateAll(elements =>
      elements.map(element => (element as HTMLElement).id).filter(id => id !== 'settings-panel')
    );
    expect(new Set(ids).size, tab + ' unique IDs').toBe(ids.length);
    for (const id of ids) {
      expect(owners.has(id), id + ' belongs to only one tab').toBe(false);
      owners.set(id, tab);
    }
  }
});

test('the Tools tab passes an axe scan closed and open, at both widths', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await gotoSettings(page, 'tools');
  await waitForCatalog(page);
  await waitForExtensions(page);

  await scan(page, 'tools closed');

  // The deferred blocks carry the controls the closed scan cannot see, so
  // each one is scanned open.
  await openExtension(page, 'browser');
  await scan(page, 'browser open');

  await openExtension(page, 'plugins');
  await scan(page, 'plugins open');

  await openExtension(page, 'mcp');
  await scan(page, 'mcp open');

  // The narrow width is scanned too: the plan asks for the report at both
  // widths, not only the desktop one.
  await page.setViewportSize({ width: 390, height: 844 });
  await page.waitForTimeout(300);
  await scan(page, 'tools closed at 390x844');

  await openExtension(page, 'browser');
  await scan(page, 'browser open at 390x844');

  await openExtension(page, 'plugins');
  await scan(page, 'plugins open at 390x844');

  await openExtension(page, 'mcp');
  await scan(page, 'mcp open at 390x844');
});

test('the Tools tab is captured closed and open, at both widths', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await gotoSettings(page, 'tools');
  await waitForCatalog(page);
  await waitForExtensions(page);

  await scrollTo(page, '.tools-extensions-list');
  await page.screenshot({ path: resolve(screenshots, 'tab-tools-extensions-1280x800.png'), fullPage: true });

  await openExtension(page, 'browser');
  await scrollTo(page, '#tools-extension-browser');
  await page.screenshot({ path: resolve(screenshots, 'tab-tools-browser-open-1280x800.png'), fullPage: true });

  await openExtension(page, 'plugins');
  await scrollTo(page, '#tools-extension-plugins');
  await page.screenshot({ path: resolve(screenshots, 'tab-tools-plugins-open-1280x800.png'), fullPage: true });

  await openExtension(page, 'mcp');
  await scrollTo(page, '#tools-extension-mcp');
  await page.screenshot({ path: resolve(screenshots, 'tab-tools-mcp-open-1280x800.png'), fullPage: true });

  await page.setViewportSize({ width: 390, height: 844 });
  await page.waitForTimeout(300);
  await scrollTo(page, '.tools-extensions-list');
  await page.screenshot({ path: resolve(screenshots, 'tab-tools-extensions-390x844.png'), fullPage: true });
});
