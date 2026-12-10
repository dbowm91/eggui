import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/space/010/screenshots');

type PageSummary = { id: string; title: string };

async function createPage(request: APIRequestContext, title: string): Promise<PageSummary> {
  const response = await request.post('/api/v1/pages', { headers, data: { title, body_md: '# ' + title } });
  expect([200, 201], await response.text()).toContain(response.status());
  const value = await response.json() as PageSummary | { page?: PageSummary };
  const created = 'page' in value && value.page ? value.page : value as PageSummary;
  expect(created.id).toBeTruthy();
  return created;
}

async function visiblePageIds(page: Page, trackedIds: string[]): Promise<string[]> {
  const ids = await page.locator('.space-tree-panel [role="treeitem"]').evaluateAll(items =>
    items.map(item => item.getAttribute('data-page-id'))
  );
  return ids.filter((id): id is string => id !== null && trackedIds.includes(id));
}

async function reloadAndExpectOrder(page: Page, url: string, ids: string[], expected: string[]) {
  await page.goto(url);
  await expect(page.locator('.space-tree-panel [role="tree"]')).toBeVisible();
  await expect.poll(() => visiblePageIds(page, ids)).toEqual(expected);
}

test('Space page rows reorder by keyboard and keep sibling order after reload', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  await page.setViewportSize({ width: 1440, height: 900 });
  const run = Date.now().toString(36) + '-' + Math.random().toString(16).slice(2, 8);
  const first = await createPage(request, 'M010 page order A ' + run);
  const second = await createPage(request, 'M010 page order B ' + run);
  const third = await createPage(request, 'M010 page order C ' + run);
  const ids = [first.id, second.id, third.id];
  const initial = [third.id, second.id, first.id];
  const movedDown = [second.id, third.id, first.id];
  const url = '/#/space/pages/' + encodeURIComponent(third.id);
  // The server answers with every root page, so only the tracked ones are compared.
  const trackedOrder = (pages: PageSummary[]): string[] => pages.map(item => item.id).filter(id => ids.includes(id));

  await page.goto(url);
  const tree = page.locator('.space-tree-panel [role="tree"]');
  await expect(tree).toBeVisible();
  await expect(tree.getByRole('treeitem', { name: third.title, exact: true })).toBeVisible();
  await expect.poll(() => visiblePageIds(page, ids)).toEqual(initial);

  const actions = page.getByRole('button', { name: 'Actions for ' + third.title, exact: true });
  await actions.focus();
  await page.keyboard.press('ArrowDown');
  await expect(page.getByRole('menu')).toBeVisible();
  expect(await page.getByRole('menuitem', { name: 'Move up' }).getAttribute('aria-disabled')).toBe('true');
  expect(await page.getByRole('menuitem', { name: 'Move down' }).getAttribute('aria-disabled')).not.toBe('true');

  const downResponse = page.waitForResponse(response =>
    response.request().method() === 'POST' && response.url().endsWith('/api/v1/pages/' + encodeURIComponent(third.id) + '/order')
  );
  await page.getByRole('menuitem', { name: 'Move down' }).press('Enter');
  const downResult = await downResponse;
  expect(downResult.status()).toBe(200);
  expect(trackedOrder(await downResult.json() as PageSummary[])).toEqual(movedDown);
  await expect.poll(() => visiblePageIds(page, ids)).toEqual(movedDown);
  await expect(tree.getByRole('treeitem', { name: third.title, exact: true })).toBeFocused();
  await reloadAndExpectOrder(page, url, ids, movedDown);

  const upActions = page.getByRole('button', { name: 'Actions for ' + third.title, exact: true });
  await upActions.focus();
  await page.keyboard.press('ArrowDown');
  await expect(page.getByRole('menu')).toBeVisible();
  const upResponse = page.waitForResponse(response =>
    response.request().method() === 'POST' && response.url().endsWith('/api/v1/pages/' + encodeURIComponent(third.id) + '/order')
  );
  await page.getByRole('menuitem', { name: 'Move up' }).press('Enter');
  const upResult = await upResponse;
  expect(upResult.status()).toBe(200);
  expect(trackedOrder(await upResult.json() as PageSummary[])).toEqual(initial);
  await expect.poll(() => visiblePageIds(page, ids)).toEqual(initial);
  await reloadAndExpectOrder(page, url, ids, initial);
  await page.screenshot({ path: resolve(evidence, 'space-m010-order-1440.png'), fullPage: true });
});

test('Space M010 offers the same reorder on the phone list and keeps its target size', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  await page.setViewportSize({ width: 390, height: 844 });
  const run = Date.now().toString(36) + '-' + Math.random().toString(16).slice(2, 8);
  const first = await createPage(request, 'M010 phone order A ' + run);
  const second = await createPage(request, 'M010 phone order B ' + run);
  const ids = [first.id, second.id];
  const trackedOrder = (pages: PageSummary[]): string[] => pages.map(item => item.id).filter(id => ids.includes(id));

  await page.goto('/#/space/pages');
  const list = page.locator('.space-inline-pages');
  await expect(list).toBeVisible();
  await expect(list.locator('[role="tree"]')).toBeVisible();

  const trigger = list.getByRole('button', { name: 'Actions for ' + first.title, exact: true });
  await expect(trigger).toBeVisible();
  const box = await trigger.boundingBox();
  expect(box).not.toBeNull();
  expect(box!.width, 'the phone list row menu target is at least 44 CSS pixels').toBeGreaterThanOrEqual(44);
  expect(box!.height, 'the phone list row menu target is at least 44 CSS pixels').toBeGreaterThanOrEqual(44);

  const order = page.waitForResponse(response =>
    response.request().method() === 'POST' && response.url().endsWith('/api/v1/pages/' + encodeURIComponent(first.id) + '/order')
  );
  await trigger.click();
  await page.getByRole('menuitem', { name: 'Move up' }).click();
  const result = await order;
  expect(result.status()).toBe(200);
  expect(trackedOrder(await result.json() as PageSummary[])).toEqual([first.id, second.id]);
  await expect.poll(() => list.locator('[role="treeitem"]').evaluateAll((items, tracked) =>
    items.map(item => item.getAttribute('data-page-id')).filter((id): id is string => id !== null && tracked.includes(id)),
    ids
  )).toEqual([first.id, second.id]);

  await page.screenshot({ path: resolve(evidence, 'space-m010-order-390.png'), fullPage: true });
});
