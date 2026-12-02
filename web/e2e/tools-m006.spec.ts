import { mkdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, test } from '@playwright/test';
import { gotoSettings } from './settings-nav';

const evidence = resolve(process.cwd(), '../plans/closure/tools/006');

test.beforeAll(() => {
  mkdirSync(evidence, { recursive: true });
});

/**
 * Tools M006's browser gate: one row per catalog entry, grouped under the wire
 * tool the provider actually sees, with the measured surface beside the goal.
 */
test('the tools page groups actions under one wire at 1280 and 390', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await gotoSettings(page, 'tools');
  await expect(page.getByRole('heading', { name: 'Tool catalog', exact: true })).toBeVisible();

  const summary = page.locator('.tools-summary');
  await expect(summary).toContainText('active for a new chat');
  await expect(summary).toContainText('Tool definitions:');

  await page.locator('.tools-group-button[data-group="browser"]').click();
  const group = page.locator('#tools-group-browser');
  await expect(group).toBeVisible();
  await expect(group.locator('.tools-wire')).toContainText('browser');
  await expect(group.locator('.tools-wire')).toContainText('9 actions');
  const first = group.locator('.tools-row').first();
  await expect(first).toContainText('action:');
  await expect(first).toContainText('browser_navigate');
  await page.screenshot({
    path: resolve(evidence, 'm006-tools-1280.png'),
    fullPage: true,
    animations: 'disabled'
  });

  await page.setViewportSize({ width: 390, height: 844 });
  await page.reload();
  await gotoSettings(page, 'tools');
  await page.locator('.tools-group-button[data-group="browser"]').click();
  await expect(page.locator('#tools-group-browser .tools-wire')).toContainText('browser');
  await page.screenshot({
    path: resolve(evidence, 'm006-tools-390.png'),
    fullPage: true,
    animations: 'disabled'
  });
});
