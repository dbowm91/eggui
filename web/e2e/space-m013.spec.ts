import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';

// Space M013 browser gate: the Pages view at the owner's scale.
//
// The owner asked for a Space that is not jumbled: a toolbar that is a
// toolbar, type on the app's house scale, one page list when no page is
// open, and one control per idea at every width. The gate measures each of
// those in the running build.

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/space/013/screenshots');

async function seedPage(request: APIRequestContext, title: string, body: string): Promise<string> {
  const created = await request.post('/api/v1/pages', { headers, data: { title, body_md: body } });
  expect([200, 201], await created.text()).toContain(created.status());
  const value = await created.json() as { id?: string; page?: { id: string } };
  return (value.page?.id ?? value.id) as string;
}

/** The font size of the first element that matches, in pixels. */
async function fontSize(page: Page, selector: string): Promise<number> {
  const size = await page.locator(selector).first().evaluate(element => getComputedStyle(element).fontSize);
  return Number.parseFloat(size);
}

test.beforeAll(async () => {
  await mkdir(evidence, { recursive: true });
});

test('Space M013 keeps the toolbar a toolbar and the chrome on the house scale', async ({ page, request }) => {
  test.setTimeout(120_000);
  const run = Date.now().toString(36);
  const id = await seedPage(request, 'M013 page ' + run, '# M013\n\nThe owner writes here.\n');

  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/#/space/pages/' + encodeURIComponent(id));
  const editor = page.getByRole('textbox', { name: 'Markdown editor' });
  await expect(editor).toBeVisible();

  // With a page open the toolbar holds the three controls: the new page, the
  // agent and the one menu that carries the page-scoped actions.
  const toolbar = page.locator('.space-toolbar');
  await expect(toolbar.getByRole('button', { name: 'New page', exact: true })).toBeVisible();
  await expect(toolbar.getByRole('button', { name: 'Agent', exact: true })).toBeVisible();
  expect(await toolbar.locator('button').count(), 'the toolbar holds three buttons').toBe(3);

  await toolbar.getByRole('button', { name: 'More page actions' }).click();
  const menu = page.getByRole('menu');
  await expect(menu).toBeVisible();
  for (const action of ['New subpage', 'Rename', 'Move', 'Revisions', 'Insert file', 'Export', 'Archive']) {
    await expect(menu.getByRole('menuitem', { name: action, exact: true })).toBeVisible();
  }
  await expect(menu.getByRole('menuitem')).toHaveCount(7);
  await page.keyboard.press('Escape');

  // The chrome sits on the app's house scale of 11 to 14 pixels. The document
  // body is not chrome and keeps its own size.
  expect(await fontSize(page, '.space-page-header h1'), 'the Space heading').toBeLessThanOrEqual(20);
  expect(await fontSize(page, '.space-tree-panel .space-tree-title'), 'a tree row').toBeLessThanOrEqual(14);
  expect(await fontSize(page, '.space-panel-heading h2'), 'the panel heading').toBeLessThanOrEqual(14);
  // Space M014 moved the page details into a drawer the owner opens, so the
  // heading is measured inside the drawer.
  await page.getByRole('button', { name: 'Details', exact: true }).click();
  expect(await fontSize(page, '.space-details h2'), 'the details heading').toBeLessThanOrEqual(14);
  await page.getByRole('button', { name: 'Close', exact: true }).click();

  // With no page open the page-scoped controls are not drawn at all.
  await page.goto('/#/space/pages');
  await expect(page.locator('.space-tree-panel .space-tree-item').first()).toBeVisible();
  await expect(toolbar.getByRole('button', { name: 'New page', exact: true })).toBeVisible();
  expect(await toolbar.locator('button').count(), 'the empty toolbar holds one button').toBe(1);
});

test('Space M013 shows the page list alone when no page is open', async ({ page, request }) => {
  test.setTimeout(120_000);
  const run = Date.now().toString(36);
  await seedPage(request, 'M013 list page ' + run, '# M013 list\n');

  await page.setViewportSize({ width: 1025, height: 1363 });
  await page.goto('/#/space/pages');
  await expect(page.locator('.space-tree-panel .space-tree-item').first()).toBeVisible();
  // The empty editor canvas and the empty details column are gone: the row
  // holds the page list.
  await expect(page.locator('.space-editor'), 'the empty editor is not drawn').toBeHidden();
  await expect(page.locator('.space-details'), 'the empty details column is not drawn').toBeHidden();
  await expect(page.locator('.space-tree-panel'), 'the page list keeps its column').toBeVisible();

  // A page brings the document back.
  await page.locator('.space-tree-panel .space-tree-item').first().click();
  await expect(page.locator('.space-editor'), 'the editor returns with a page').toBeVisible();
  await expect(page.locator('.space-details'), 'the details drawer stays closed until it is asked for').toHaveCount(0);
  await page.getByRole('button', { name: 'Details', exact: true }).click();
  await expect(page.locator('.space-details'), 'the details drawer returns with a page').toBeVisible();
  await page.getByRole('button', { name: 'Close', exact: true }).click();
});

test('Space M013 shows one Archived control and one Agent control at every width', async ({ page, request }) => {
  test.setTimeout(120_000);
  const run = Date.now().toString(36);
  const id = await seedPage(request, 'M013 single control ' + run, '# M013 controls\n');

  for (const width of [1440, 1025, 390]) {
    await page.setViewportSize({ width, height: 900 });
    await page.goto('/#/space/pages/' + encodeURIComponent(id));
    // The page is open when its document is drawn.
    await expect(page.locator('.space-document')).toBeVisible();
    await expect(
      page.getByRole('checkbox', { name: 'Archived' }),
      'one Archived control with a page open at ' + width + 'px'
    ).toHaveCount(1);
    await expect(
      page.getByRole('button', { name: 'Agent', exact: true }),
      'one Agent control with a page open at ' + width + 'px'
    ).toHaveCount(1);

    await page.goto('/#/space/pages');
    // The phone shows the list in the page itself, so the visible row is
    // the one the owner is looking at.
    await expect(page.locator('.space-tree-item:visible').first()).toBeVisible();
    await expect(
      page.getByRole('checkbox', { name: 'Archived' }),
      'one Archived control with no page open at ' + width + 'px'
    ).toHaveCount(1);
    await expect(
      page.getByRole('button', { name: 'Agent', exact: true }),
      'no Agent control without a page open at ' + width + 'px'
    ).toHaveCount(0);
  }
});

test('Space M013 captures the refined Space page', async ({ page, request }) => {
  test.setTimeout(120_000);
  const run = Date.now().toString(36);
  const id = await seedPage(request, 'M013 capture ' + run, '# M013 capture\n\nThe owner writes here.\n\n## Notes\n\n- one\n- two\n');

  for (const size of [{ w: 1440, h: 900 }, { w: 1025, h: 1363 }, { w: 390, h: 844 }]) {
    await page.setViewportSize({ width: size.w, height: size.h });
    await page.goto('/#/space/pages/' + encodeURIComponent(id));
    // The page is open when its document is drawn.
    await expect(page.locator('.space-document')).toBeVisible();
    // The tree fills from its own read, so the frame waits for it. On a
    // phone the tree lives in the sheet and the page control is the frame.
    if (size.w > 640) await expect(page.locator('.space-tree-item:visible').first()).toBeVisible();
    else await expect(page.locator('.space-pages-trigger')).toBeVisible();
    await page.screenshot({ path: resolve(evidence, 'space-m013-page-' + size.w + '.png'), fullPage: true });
  }

  await page.setViewportSize({ width: 1025, height: 1363 });
  await page.goto('/#/space/pages');
  await expect(page.locator('.space-tree-panel .space-tree-item').first()).toBeVisible();
  await page.screenshot({ path: resolve(evidence, 'space-m013-list-1025.png'), fullPage: true });
});
