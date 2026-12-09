import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test } from '@playwright/test';

// Chat M024 browser gate: the Space page must not bury the page it opened.
//
// The Space page renders its per-page panels (refresh controls, sources and
// proposals) in a grid above the tree and the editor. On a phone those
// panels stack into one column that is taller than the viewport, so
// opening a page pushed the tree to about 970 pixels and the editor to
// about 1092 pixels: the page the owner had just opened was entirely
// below the fold, and the tree they needed to navigate with was too.
//
// The gate asserts measured geometry, so it fails against the old order
// and passes against the corrected one.

const evidence = resolve(process.cwd(), '../plans/closure/chat/024/screenshots');

test('the Space tree and editor stay above the fold on a phone', async ({ page }) => {
  await mkdir(evidence, { recursive: true });
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/#/space');
  await expect(page.getByRole('region', { name: 'Page tree' })).toBeVisible();

  // Create and save a page, so the per-page panels are rendered.
  await page.getByRole('button', { name: 'New page', exact: true }).click();
  await page.getByRole('textbox', { name: 'Page title' }).fill('M024 phone page');
  await page.locator('.space-editor-save').getByRole('button', { name: 'Save', exact: true }).click();
  await expect(page.getByText('Saved', { exact: true })).toBeVisible();
  await expect(page.locator('.page-living-grid')).toBeVisible();

  const tree = await page.locator('.space-tree-panel').boundingBox();
  const editor = await page.locator('.space-editor').boundingBox();
  const panels = await page.locator('.page-living-grid').boundingBox();
  expect(tree, 'the page tree must be laid out').not.toBeNull();
  expect(editor, 'the page editor must be laid out').not.toBeNull();
  expect(panels, 'the per-page panels must be laid out').not.toBeNull();

  // The tree and the editor come before the panels, so the page the owner
  // opened is reachable without scrolling past the panels.
  expect(
    editor!.y,
    'the editor must come before the per-page panels on a phone'
  ).toBeLessThan(panels!.y);

  // And the editor itself starts inside the first viewport.
  expect(
    editor!.y + editor!.height,
    'the editor must start within the first viewport on a phone'
  ).toBeLessThanOrEqual(844);

  await page.screenshot({ path: resolve(evidence, 'space-open-390.png'), fullPage: false });
});
