import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/space/008/screenshots');

const checklistBody = [
  '# Plan',
  '',
  '- [ ] Buy milk',
  '- [ ] Ship the release',
  '- [x] Already done'
].join('\n');

async function seedPage(request: APIRequestContext, title: string, body: string): Promise<string> {
  const response = await request.post('/api/v1/pages', { headers, data: { title, body_md: body } });
  expect([200, 201], await response.text()).toContain(response.status());
  const value = await response.json() as { id?: string; page?: { id: string } };
  const id = value.page?.id ?? value.id;
  expect(id).toBeTruthy();
  return id as string;
}

async function storedBody(request: APIRequestContext, id: string): Promise<string> {
  const response = await request.get('/api/v1/pages/' + encodeURIComponent(id), { headers: { Origin: origin } });
  expect(response.status(), await response.text()).toBe(200);
  return (await response.json() as { body_md: string }).body_md;
}

async function openPage(page: Page, id: string, width: number, height: number): Promise<void> {
  await page.setViewportSize({ width, height });
  await page.goto('/');
  await page.evaluate(() => localStorage.setItem('eggui.theme', 'light'));
  await page.goto('/#/space/pages/' + encodeURIComponent(id));
  await expect(page.getByRole('region', { name: 'Space' })).toBeVisible();
  await expect(page.getByRole('textbox', { name: 'Markdown editor' })).toHaveValue(checklistBody);
}

test('Space M008 checks a checklist item in the preview and keeps it as a revision', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const id = await seedPage(request, 'M008 checklist fixture', checklistBody);
  await openPage(page, id, 1440, 900);

  const toggle = page.locator('input.page-task-item').first();
  await expect(toggle).not.toBeChecked();
  const saved = page.waitForResponse(response =>
    response.request().method() === 'PATCH' && response.url().endsWith('/api/v1/pages/' + encodeURIComponent(id) + '/checklist')
  );
  await toggle.click();
  expect((await saved).status()).toBe(200);
  await expect(page.locator('input.page-task-item').first()).toBeChecked();
  await expect(page.locator('.page-checklist-notice')).toContainText('Checked “Buy milk”');
  expect(await storedBody(request, id)).toBe(checklistBody.replace('- [ ] Buy milk', '- [x] Buy milk'));

  const unchecked = page.waitForResponse(response =>
    response.request().method() === 'PATCH' && response.url().endsWith('/api/v1/pages/' + encodeURIComponent(id) + '/checklist')
  );
  await page.locator('input.page-task-item').first().click();
  expect((await unchecked).status()).toBe(200);
  await expect(page.locator('input.page-task-item').first()).not.toBeChecked();
  await expect(page.locator('.page-checklist-notice')).toContainText('Unchecked “Buy milk”');
  expect(await storedBody(request, id)).toBe(checklistBody);

  await page.screenshot({ path: resolve(evidence, 'space-m008-checklist-1440.png'), fullPage: true });
});

test('Space M008 keeps the checklist target large on a phone and passes the accessibility scan', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const id = await seedPage(request, 'M008 checklist phone fixture', checklistBody);
  await openPage(page, id, 390, 844);

  const toggle = page.locator('input.page-task-item').first();
  const box = await toggle.boundingBox();
  expect(box).not.toBeNull();
  expect(box!.width, 'the phone checklist target is at least 44 CSS pixels').toBeGreaterThanOrEqual(44);
  expect(box!.height, 'the phone checklist target is at least 44 CSS pixels').toBeGreaterThanOrEqual(44);

  const accessibility = await new AxeBuilder({ page }).include('.space-page').analyze();
  const violations = accessibility.violations.flatMap(violation => violation.nodes.map(node => ({ id: violation.id, target: node.target, failure: node.failureSummary })));
  expect(violations, JSON.stringify(violations)).toEqual([]);

  await page.screenshot({ path: resolve(evidence, 'space-m008-checklist-390.png'), fullPage: true });
});

test('Space M008 keeps the draft when the page moved on under the owner', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const id = await seedPage(request, 'M008 conflict fixture', checklistBody);
  await openPage(page, id, 1440, 900);

  // The page moves on while the owner looks at it.
  const head = await request.get('/api/v1/pages/' + encodeURIComponent(id), { headers: { Origin: origin } });
  const current = await head.json() as { revision: number };
  const moved = await request.patch('/api/v1/pages/' + encodeURIComponent(id), {
    headers,
    data: { body_md: checklistBody + '\nAdded elsewhere.\n', expected_revision: current.revision }
  });
  expect(moved.status(), await moved.text()).toBe(200);

  const stale = page.waitForResponse(response =>
    response.request().method() === 'PATCH' && response.url().endsWith('/api/v1/pages/' + encodeURIComponent(id) + '/checklist')
  );
  await page.locator('input.page-task-item').first().click();
  expect((await stale).status()).toBe(409);
  await expect(page.getByRole('alert')).toContainText('Your draft remains unchanged.');
  await expect(page.locator('input.page-task-item').first()).not.toBeChecked();
  expect(await storedBody(request, id)).toContain('Added elsewhere.');
  expect(await storedBody(request, id)).toContain('- [ ] Buy milk');

  await page.screenshot({ path: resolve(evidence, 'space-m008-conflict-1440.png'), fullPage: true });
});
