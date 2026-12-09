import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type Page } from '@playwright/test';

// Chat M025 browser gate: the Space page must be read in the order it is
// drawn, and everything on it must be reachable.
//
// Chat M024 put the tree and the editor before the per-page panels on a
// phone with a CSS `order` rule. `order` moves a flex child visually and
// leaves the DOM alone, so a keyboard or screen-reader user still reached
// the panels before the page they had just opened: the DOM order and the
// visual order disagreed.
//
// The panels also sat outside any scroll area. The Space page had no
// scroller of its own and its parent clips, so the panels below the fold
// could not be reached at all.
//
// The gate asserts the reading order and the reachability, so it fails
// against the old rules and passes against the new ones.

const evidence = resolve(process.cwd(), '../plans/closure/chat/025/screenshots');

async function openPage(page: Page) {
  await page.getByRole('button', { name: 'New page', exact: true }).click();
  await page.getByRole('textbox', { name: 'Page title' }).fill('M025 reading order page');
  await page.locator('.space-editor-save').getByRole('button', { name: 'Save', exact: true }).click();
  await expect(page.getByText('Saved', { exact: true })).toBeVisible();
  await expect(page.locator('.page-living-grid')).toBeVisible();
}

test('the Space page is read in the order it is drawn', async ({ page }) => {
  await mkdir(evidence, { recursive: true });

  for (const width of [1440, 390]) {
    await page.setViewportSize({ width, height: width === 390 ? 844 : 1000 });
    await page.goto('/#/space');
    if (width === 390) {
      // M027: on a phone the tree lives in the page list, not in the column.
      await expect(page.locator('.space-pages-trigger')).toBeVisible();
    } else {
      await expect(page.getByRole('region', { name: 'Page tree' })).toBeVisible();
    }
    await openPage(page);

    const order = await page.evaluate(() => {
      const content = document.querySelector('.space-content');
      const panels = document.querySelector('.page-living-grid');
      const focusable = 'a[href], button, input, select, textarea, [tabindex]:not([tabindex="-1"])';
      const all = Array.from(document.querySelectorAll(focusable));
      const contentItems = Array.from(content.querySelectorAll(focusable)).map(el => all.indexOf(el));
      const panelItems = Array.from(panels.querySelectorAll(focusable)).map(el => all.indexOf(el));
      return {
        contentPrecedesPanels:
          (content.compareDocumentPosition(panels) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0,
        lastContentIndex: Math.max(...contentItems),
        firstPanelIndex: Math.min(...panelItems)
      };
    });

    // The page comes before the panels in the document, so the tab order
    // reaches the page the owner opened before the panels that manage it.
    expect(
      order.contentPrecedesPanels,
      `the page content must precede the panels in the DOM at ${width}px`
    ).toBe(true);
    expect(
      order.firstPanelIndex,
      `the panels must be focused after the page content at ${width}px`
    ).toBeGreaterThan(order.lastContentIndex);

    // And the drawing agrees with the document.
    const editor = await page.locator('.space-editor').boundingBox();
    const panels = await page.locator('.page-living-grid').boundingBox();
    expect(editor!.y, `the page must be drawn above the panels at ${width}px`).toBeLessThan(panels!.y);
  }

  await page.setViewportSize({ width: 390, height: 844 });
  await page.evaluate(() => {
    const space = document.querySelector('.space-page');
    if (space) space.scrollTop = 0;
  });
  await page.waitForTimeout(300);
  await page.screenshot({ path: resolve(evidence, 'space-page-390.png'), fullPage: false });
});

test('the Space page scrolls, so the panels below the fold are reachable', async ({ page }) => {
  await mkdir(evidence, { recursive: true });
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/#/space');
  // M027: on a phone the tree lives in the page list, not in the column.
  await expect(page.locator('.space-pages-trigger')).toBeVisible();
  await openPage(page);

  const space = page.locator('.space-page');
  const scrollable = await space.evaluate(element => element.scrollHeight > element.clientHeight + 1);
  expect(scrollable, 'the Space page must own a scroll area').toBe(true);

  // A wheel gesture over the Space heading scrolls the page.
  await page.locator('.space-page-header h1').hover();
  await page.mouse.wheel(0, 300);
  await page.waitForTimeout(300);
  const scrolled = await space.evaluate(element => element.scrollTop);
  expect(scrolled, 'the owner must be able to scroll the Space page').toBeGreaterThan(0);

  // At the bottom of the page the panels are on screen.
  const reach = await space.evaluate(element => {
    element.scrollTop = 99999;
    const panels = document.querySelector('.page-living-grid');
    const box = panels.getBoundingClientRect();
    return { panelsBottom: Math.round(box.bottom), viewHeight: window.innerHeight };
  });
  expect(
    reach.panelsBottom,
    'the panels must be reachable by scrolling the Space page'
  ).toBeLessThanOrEqual(reach.viewHeight);

  await page.screenshot({ path: resolve(evidence, 'space-panels-390.png'), fullPage: false });
});