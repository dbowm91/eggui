import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext } from '@playwright/test';

// Chat M027 browser gate: a phone must be able to reach every page.
//
// The Space page put the tree in a 122-pixel strip above the editor, so a
// phone showed two or three rows out of seventeen and the row below them
// was cut in half. The phone now opens the page list as a full-screen
// sheet that holds every page, and the editor takes the room the strip
// used to take.

// M028: with no page open the phone shows the page list in the page itself,
// so the control that opens the sheet appears once a page is open.

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/chat/027/screenshots');

const titles = Array.from({ length: 17 }, (_, index) => 'Phone page ' + String(index + 1).padStart(2, '0'));

async function seedPages(request: APIRequestContext) {
  for (const title of titles) {
    const created = await request.post('/api/v1/pages', { headers, data: { title } });
    expect([200, 201], 'a seeded page must be accepted').toContain(created.status());
  }
}

async function openAPage(page: import('@playwright/test').Page) {
  // M028: the phone shows the page list in the page itself until a page is
  // open, so a page is opened from there.
  await page.locator('.space-inline-pages .space-tree-item').first().click();
  await expect(page.locator('.space-editor')).toBeVisible();
}

test('the phone lists every page in a full-screen sheet', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  await seedPages(request);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/#/space/pages');

  // The 122-pixel strip is gone and a control replaces it.
  await expect(page.locator('.space-tree-panel')).toBeHidden();
  await openAPage(page);
  const trigger = page.locator('.space-pages-trigger');
  await expect(trigger).toBeVisible();
  await expect(trigger).toContainText('Pages');
  const label = (await trigger.innerText()).replace(/\s+/g, ' ');
  expect(label, 'the control must say how many pages there are').toMatch(/Pages \d+/);
  // The list is loaded, so the count is real.
  await expect(trigger.locator('.space-pages-count')).not.toHaveText('0');

  await page.screenshot({ path: resolve(evidence, 'space-phone-390.png'), fullPage: false });

  await trigger.click();
  const sheet = page.locator('.space-pages-sheet');
  await expect(sheet).toBeVisible();
  const box = await sheet.boundingBox();
  expect(box!.width, 'the sheet must use the whole phone width').toBeGreaterThanOrEqual(389);
  expect(box!.height, 'the sheet must use the whole phone height').toBeGreaterThanOrEqual(843);

  // Every seeded page is listed, and every one of them can be reached.
  for (const title of titles) {
    const item = sheet.locator('.space-tree-item').filter({ hasText: title }).first();
    await item.scrollIntoViewIfNeeded();
    await expect(item, 'the sheet must list ' + title).toBeVisible();
    const clipped = await item.locator('.space-tree-title').evaluate(element => element.scrollWidth > element.clientWidth + 1);
    expect(clipped, 'the page title must not be cut off in the sheet: ' + title).toBe(false);
  }

  await page.screenshot({ path: resolve(evidence, 'space-pages-sheet-390.png'), fullPage: false });
});

test('a tap in the list opens the page', async ({ page, request }) => {
  await seedPages(request);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/#/space/pages');
  await openAPage(page);
  await page.locator('.space-pages-trigger').click();
  const sheet = page.locator('.space-pages-sheet');
  await expect(sheet).toBeVisible();

  // The page behind the list must not swallow every tap while the list is
  // open, or the rows would be drawn but dead.
  const bodyPointerEvents = await page.evaluate(() => getComputedStyle(document.body).pointerEvents);
  expect(bodyPointerEvents, 'the page behind the list must stay reachable').not.toBe('none');

  const item = sheet.locator('.space-tree-item').filter({ hasText: 'Phone page 07' }).first();
  await item.scrollIntoViewIfNeeded();
  await item.click();
  await expect(sheet, 'the list must close when a page is picked').toHaveCount(0, { timeout: 10_000 });
  await expect(page).toHaveURL(/#\/space\/pages\/.+/);
  await expect(page.getByRole('textbox', { name: 'Page title' })).toHaveValue('Phone page 07');
});

test('the page sheet works from the keyboard alone', async ({ page, request }) => {
  await seedPages(request);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/#/space/pages');
  await openAPage(page);
  const trigger = page.locator('.space-pages-trigger');
  await trigger.click();
  const sheet = page.locator('.space-pages-sheet');
  await expect(sheet).toBeVisible();

  // Tab reaches the tree, which is one stop, and the arrow keys move it.
  await page.locator('.space-pages-sheet .space-tree-item').first().focus();
  const first = await page.evaluate(() => document.activeElement?.textContent?.trim() ?? '');
  await page.keyboard.press('ArrowDown');
  const second = await page.evaluate(() => document.activeElement?.textContent?.trim() ?? '');
  expect(second, 'the arrow keys must move the tree').not.toBe(first);

  // Enter opens the page and the sheet closes.
  await page.keyboard.press('Enter');
  await expect(sheet).toHaveCount(0, { timeout: 10_000 });
  await expect(page).toHaveURL(/#\/space\/pages\/.+/);
  const focused = await page.evaluate(() => document.activeElement?.className ?? '');
  expect(focused, 'the focus must come back to the control').toContain('space-pages-trigger');

  // Escape closes the sheet without opening anything.
  await trigger.click();
  await expect(sheet).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(sheet).toHaveCount(0, { timeout: 10_000 });
});

test('the editor takes the room the page strip used to take', async ({ page, request }) => {
  await seedPages(request);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/#/space/pages');
  await page.getByRole('button', { name: 'New page', exact: true }).click();
  await page.getByRole('textbox', { name: 'Page title' }).fill('M027 phone page');
  await page.locator('.space-editor-save').getByRole('button', { name: 'Save', exact: true }).click();
  await expect(page.getByText('Saved', { exact: true })).toBeVisible();

  const editor = await page.locator('.space-editor').boundingBox();
  expect(editor, 'the page editor must be laid out').not.toBeNull();
  // Space M015: the per-page panels live in the details drawer, so the editor
  // takes the room the panels used to take and nothing stands between the
  // owner and the page they just opened.
  expect(editor!.y + editor!.height, 'the editor must start within the first viewport on a phone').toBeLessThanOrEqual(844);

  await page.getByRole('button', { name: 'Details', exact: true }).click();
  await expect(page.locator('.page-living-grid')).toBeVisible();
  const panels = await page.locator('.page-living-grid').boundingBox();
  expect(panels, 'the per-page panels must be laid out').not.toBeNull();
});

test('the desktop keeps the tree in its column', async ({ page, request }) => {
  await seedPages(request);
  for (const width of [641, 1000, 1440]) {
    await page.setViewportSize({ width, height: 900 });
    await page.goto('/#/space/pages');
    await expect(page.locator('.space-tree-panel'), 'the tree must stay in its column at ' + width + 'px').toBeVisible();
    const inLayout = await page.locator('.space-pages-trigger').evaluate(element => element.getClientRects().length > 0);
    expect(inLayout, 'the phone control must stay out of the desktop layout at ' + width + 'px').toBe(false);
  }
});
