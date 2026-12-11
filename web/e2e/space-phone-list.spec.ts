import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext } from '@playwright/test';

// Chat M028 browser gate: on a phone the page list is the page.
//
// With no page open the Space page drew an empty editor canvas that asked
// the owner to select a page or create one. The list is the Space page's
// content, so it stands there now: every page is on screen when the phone
// opens the Space, the new-page action sits in the list's own header, and
// the toolbar and the page control step aside while no page is open.

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
// M029: the frames belong to the milestone that last changed this gate, so a
// re-run does not overwrite the M028 record's own evidence.
const evidence = resolve(process.cwd(), '../plans/closure/chat/029/screenshots');

const seeded = 17;

async function seedPages(request: APIRequestContext, run: string) {
  for (let index = 1; index <= seeded; index += 1) {
    const created = await request.post('/api/v1/pages', { headers, data: { title: title(run, index) } });
    expect([200, 201], 'a seeded page must be accepted').toContain(created.status());
  }
}

function title(run: string, index: number): string {
  return 'M028 page ' + run + ' ' + String(index).padStart(2, '0');
}

test('the phone shows the page list instead of an empty canvas', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const run = Date.now().toString(36);
  await seedPages(request, run);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/#/space/pages');

  // The list is on screen...
  const list = page.locator('.space-inline-pages');
  await expect(list).toBeVisible();
  // ...and the empty canvas is not.
  await expect(page.locator('.space-editor')).toBeHidden();
  await expect(page.getByText('Select a page or create a new one')).toBeHidden();
  // The toolbar steps aside: every action in it but the new-page one needs
  // a page to act on, and the list carries that one.
  await expect(page.locator('.space-toolbar')).toBeHidden();
  await expect(page.locator('.space-pages-bar')).toBeHidden();

  // Every page is listed, with its title in full.
  for (let index = 1; index <= seeded; index += 1) {
    const name = title(run, index);
    const item = list.locator('.space-tree-item').filter({ hasText: name }).first();
    await expect(item, 'the list must show ' + name).toBeVisible();
    const clipped = await item.locator('.space-tree-title').evaluate(element => element.scrollWidth > element.clientWidth + 1);
    expect(clipped, 'the page title must not be cut off: ' + name).toBe(false);
  }

  // The list uses the phone width, and the count in its header is real.
  const box = await list.boundingBox();
  expect(box, 'the list must be laid out').not.toBeNull();
  expect(box!.width, 'the list must use the phone width, not a narrow rail').toBeGreaterThan(300);
  await expect(list.locator('.space-inline-pages-head h2')).toHaveText('Pages');
  await expect(list.locator('.space-inline-pages-head > span')).not.toHaveText('0');

  // M029: the list uses the height the toolbar and the Pages control gave
  // back. What is under it is the page's own padding and the content's own
  // border, and nothing else.
  const edge = await page.evaluate(() => {
    const spacePage = document.querySelector('.space-page');
    const content = document.querySelector('.space-content');
    const inline = document.querySelector('.space-inline-pages');
    if (!spacePage || !content || !inline) return null;
    const spaceStyle = getComputedStyle(spacePage);
    const contentStyle = getComputedStyle(content);
    return {
      listBottom: inline.getBoundingClientRect().bottom,
      pageBottom: spacePage.getBoundingClientRect().bottom,
      pagePaddingBottom: parseFloat(spaceStyle.paddingBottom),
      contentBorderBottom: parseFloat(contentStyle.borderBottomWidth),
      contentPaddingBottom: parseFloat(contentStyle.paddingBottom)
    };
  });
  expect(edge, 'the phone list must be laid out').not.toBeNull();
  const slack = edge!.pageBottom - edge!.pagePaddingBottom
    - (edge!.listBottom + edge!.contentBorderBottom + edge!.contentPaddingBottom);
  expect(slack, 'the list must reach the content edge, with no band under it').toBeLessThanOrEqual(1);
  expect(slack, 'the list must not reach past the content edge').toBeGreaterThanOrEqual(-1);

  // The new-page action is where the owner is looking, and it is the only
  // one on the phone: the toolbar's copy is hidden while no page is open.
  await expect(list.getByRole('button', { name: 'New page', exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: 'New page', exact: true })).toHaveCount(1);

  await page.screenshot({ path: resolve(evidence, 'space-list-390.png'), fullPage: false });
});

test('a tap in the list opens the page', async ({ page, request }) => {
  const run = Date.now().toString(36);
  await seedPages(request, run);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/#/space/pages');
  const list = page.locator('.space-inline-pages');
  await expect(list).toBeVisible();

  const name = title(run, 3);
  await list.locator('.space-tree-item').filter({ hasText: name }).first().click();
  await expect(page).toHaveURL(/#\/space\/pages\/.+/);
  await expect(page.getByRole('textbox', { name: 'Page title' })).toHaveValue(name);

  // The list steps aside for the page, and the page's own tools return.
  await expect(list).toBeHidden();
  await expect(page.locator('.space-editor')).toBeVisible();
  await expect(page.locator('.space-toolbar')).toBeVisible();
  await expect(page.locator('.space-pages-bar')).toBeVisible();

  await page.screenshot({ path: resolve(evidence, 'space-page-open-390.png'), fullPage: false });
});

test('the list rows meet the house touch target', async ({ page, request }) => {
  const run = Date.now().toString(36);
  await seedPages(request, run);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/#/space/pages');
  const list = page.locator('.space-inline-pages');
  await expect(list).toBeVisible();
  // The list is filled by the page load, so the rows are measured once
  // they are on the page.
  await expect(list.locator('.space-tree-item').first()).toBeVisible();

  const heights = await list.locator('.space-tree-item').evaluateAll(elements =>
    elements.map(element => Math.round(element.getBoundingClientRect().height))
  );
  expect(heights.length, 'the list must have rows').toBeGreaterThan(1);
  for (const height of heights) {
    expect(height, 'every row in the phone list must meet the 44-pixel house target').toBeGreaterThanOrEqual(44);
  }
});

test('the list opens a page from the keyboard alone', async ({ page, request }) => {
  const run = Date.now().toString(36);
  await seedPages(request, run);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/#/space/pages');
  const list = page.locator('.space-inline-pages');
  await expect(list).toBeVisible();

  // The tree keeps its own keyboard handling in the list.
  const first = list.locator('.space-tree-item').first();
  await first.focus();
  await expect(first).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await expect(list.locator('.space-tree-item').nth(1)).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(/#\/space\/pages\/.+/);
  await expect(page.locator('.space-editor')).toBeVisible();
});

test('the list creates a page where the owner is', async ({ page, request }) => {
  const run = Date.now().toString(36);
  await seedPages(request, run);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/#/space/pages');
  const list = page.locator('.space-inline-pages');
  await expect(list).toBeVisible();

  await list.getByRole('button', { name: 'New page', exact: true }).click();
  // Creating a page is a server round trip, so the editor is given the
  // same room as the round trip rather than the default five seconds.
  await expect(page.locator('.space-editor')).toBeVisible({ timeout: 30_000 });
  await expect(list).toBeHidden();
  // The focus lands on the page that was just created.
  await expect(page.getByRole('textbox', { name: 'Page title' })).toBeFocused();
});

test.describe('the list scrolls under a finger', () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test('a touch swipe scrolls the list', async ({ page, request }) => {
    await seedPages(request, Date.now().toString(36));
    await page.goto('/#/space/pages');
    const list = page.locator('.space-inline-pages');
    await expect(list).toBeVisible();
    await expect(list.locator('.space-tree-item').first()).toBeVisible();

    // The list is taller than the phone, so it has to scroll under a
    // finger and not under a wheel.
    const scroller = list.locator('.space-tree');
    const before = await scroller.evaluate(element => element.scrollTop);
    expect(before, 'the list starts at the top').toBe(0);

    const box = await scroller.boundingBox();
    expect(box, 'the list must be laid out').not.toBeNull();
    const client = await page.context().newCDPSession(page);
    const x = Math.round(box!.x + box!.width / 2);
    const fromY = Math.round(box!.y + box!.height - 40);
    const toY = Math.round(box!.y + 40);

    // A finger moves over time, so the gesture is dispatched the way a
    // finger makes it: the moves arrive a frame apart. A touch sequence
    // that lands in a single frame is read as a tap, and a tap scrolls
    // nothing.
    await client.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y: fromY }] });
    for (let step = 1; step <= 6; step += 1) {
      const y = Math.round(fromY + (toY - fromY) * (step / 6));
      await client.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: [{ x, y }] });
      await page.waitForTimeout(16);
    }
    await client.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
    await page.waitForTimeout(500);
    const after = await scroller.evaluate(element => element.scrollTop);
    expect(after, 'the list must scroll under a finger').toBeGreaterThan(before);
  });
});

test('the desktop keeps its column and shows no phone list', async ({ page, request }) => {
  const run = Date.now().toString(36);
  await seedPages(request, run);
  for (const width of [641, 1000, 1440]) {
    await page.setViewportSize({ width, height: 900 });
    await page.goto('/#/space/pages');
    const panel = page.locator('.space-tree-panel');
    await expect(panel, 'the tree must stay in its column at ' + width + 'px').toBeVisible();
    await expect(page.locator('.space-inline-pages'), 'the phone list must stay out of the desktop at ' + width + 'px').toBeHidden();
    // Space M013: with no page open the row holds the page list alone, so
    // the empty editor canvas and the empty details column are not drawn.
    await expect(page.locator('.space-editor'), 'the empty editor is not drawn at ' + width + 'px').toBeHidden();
    await expect(page.locator('.space-details'), 'the empty details column is not drawn at ' + width + 'px').toBeHidden();
    // M029: the tree fills from the store after the page has loaded, so the
    // column is only evidence once the pages it seeded are in it. The frame
    // the gate takes must show them, not an empty tree.
    await expect(
      panel.locator('.space-tree-item').filter({ hasText: title(run, 1) }).first(),
      'the tree must hold the pages it seeded at ' + width + 'px'
    ).toBeVisible();
    // A page brings the document back: the editor and the details column
    // are the row's other two columns once there is something to show.
    await panel.locator('.space-tree-item').filter({ hasText: title(run, 1) }).first().click();
    await expect(page.locator('.space-editor'), 'the editor returns with a page at ' + width + 'px').toBeVisible();
    await page.goto('/#/space/pages');
    if (width === 1440) {
      await page.screenshot({ path: resolve(evidence, 'space-desktop-1440.png'), fullPage: false });
    }
  }
});
