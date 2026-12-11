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
// Space M015 moved the per-page panels into the details drawer, so the page
// the owner opened is the first thing on the screen and the panels are read
// in the drawer that holds them.

const evidence = resolve(process.cwd(), '../plans/closure/chat/025/screenshots');

async function createPage(page: Page): Promise<void> {
  await page.getByRole('button', { name: 'New page', exact: true }).click();
  await page.getByRole('textbox', { name: 'Page title' }).fill('M025 reading order page');
  await page.locator('.space-editor-save').getByRole('button', { name: 'Save', exact: true }).click();
  await expect(page.getByText('Saved', { exact: true })).toBeVisible();
}

async function openDetails(page: Page): Promise<void> {
  await page.getByRole('button', { name: 'Details', exact: true }).click();
  await expect(page.locator('.page-living-grid')).toBeVisible();
}

test('the Space page is read in the order it is drawn', async ({ page }) => {
  test.setTimeout(120_000);
  await mkdir(evidence, { recursive: true });

  for (const width of [1440, 390]) {
    await page.setViewportSize({ width, height: width === 390 ? 844 : 1000 });
    await page.goto('/#/space');
    if (width === 390) {
      // M027: on a phone the tree lives in the page list, not in the column.
      await expect(page.locator('.space-inline-pages')).toBeVisible();
    } else {
      await expect(page.getByRole('region', { name: 'Page tree' })).toBeVisible();
    }
    await createPage(page);

    // The page the owner opened is on the screen, so nothing stands between
    // the owner and the page.
    const editor = await page.locator('.space-editor').boundingBox();
    expect(editor!.y, `the page must be on the screen at ${width}px`).toBeGreaterThanOrEqual(0);
    if (width === 390) {
      expect(
        editor!.y + editor!.height,
        'the page must start inside the first viewport on a phone'
      ).toBeLessThanOrEqual(844);
    }

    await openDetails(page);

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
  }

  await page.setViewportSize({ width: 390, height: 844 });
  await page.evaluate(() => {
    const space = document.querySelector('.space-page');
    if (space) space.scrollTop = 0;
  });
  await page.waitForTimeout(300);
  await page.screenshot({ path: resolve(evidence, 'space-page-390.png'), fullPage: false });
});

test('the details drawer scrolls, so the panels below its fold are reachable', async ({ page }) => {
  await mkdir(evidence, { recursive: true });
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/#/space');
  // M027: on a phone the tree lives in the page list, not in the column.
  await expect(page.locator('.space-inline-pages')).toBeVisible();
  await createPage(page);
  await openDetails(page);

  const drawer = page.locator('.space-details');
  const scrollable = await drawer.evaluate(element => element.scrollHeight > element.clientHeight + 1);
  expect(scrollable, 'the details drawer must own a scroll area').toBe(true);

  // At the bottom of the drawer the last control of the panels is on screen.
  const reach = await drawer.evaluate(element => {
    element.scrollTop = 99999;
    const focusable = element.querySelectorAll('button, a[href], input, select, textarea');
    const last = focusable[focusable.length - 1];
    if (!last) return null;
    const box = last.getBoundingClientRect();
    return { bottom: Math.round(box.bottom), viewHeight: window.innerHeight };
  });
  expect(reach, 'the drawer must hold the panels').not.toBeNull();
  expect(
    reach!.bottom,
    'the panels must be reachable by scrolling the details drawer'
  ).toBeLessThanOrEqual(reach!.viewHeight);

  await page.screenshot({ path: resolve(evidence, 'space-panels-390.png'), fullPage: false });
});
