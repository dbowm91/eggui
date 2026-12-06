import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { mockProviderUrl } from './test-config';

const evidence = resolve(process.cwd(), '../plans/closure/space/004/screenshots');

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const mockRoot = mockProviderUrl.replace(/\/v1$/, '');
const headers = { Origin: origin, 'Content-Type': 'application/json' };

async function createConnection(request: APIRequestContext, name: string) {
  const created = await request.post('/api/v1/connections', {
    headers,
    data: { name, base_url: mockProviderUrl }
  });
  expect(created.status(), await created.text()).toBe(201);
  return await created.json() as { id: string; name: string };
}

async function chooseModel(page: Page, connectionName: string, modelId: string) {
  await page.locator('.model-picker-trigger').click();
  const picker = page.locator('.model-picker-content');
  await expect(picker).toBeVisible();
  const connection = picker.locator('.model-picker-connections').getByRole('button', { name: connectionName, exact: true });
  if (await connection.count()) await connection.dispatchEvent('click');
  const option = picker.locator('.model-option').filter({ hasText: modelId }).first();
  await expect(option).toBeVisible({ timeout: 15_000 });
  await option.dispatchEvent('click');
  await expect(picker).toHaveCount(0);
}

async function createChat(page: Page, request: APIRequestContext) {
  await page.goto('/');
  await page.evaluate(() => localStorage.setItem('eggui.theme', 'light'));
  await page.reload();
  await page.locator('.sidebar-primary').getByRole('button', { name: 'New chat', exact: true }).click();
  await expect(page).toHaveURL(/#\/chat$/);
  const created = await request.post('/api/v1/conversations', { headers, data: {} });
  expect(created.status()).toBe(201);
  const conversation = await created.json() as { id: string };
  await page.goto('/#/chat/' + encodeURIComponent(conversation.id));
  return conversation.id;
}

async function send(page: Page, text: string) {
  await page.locator('#message-draft').fill(text);
  const started = page.waitForResponse(response =>
    response.request().method() === 'POST' && /\/api\/v1\/conversations\/[^/]+\/runs$/.test(response.url())
  );
  await page.getByRole('button', { name: 'Send message' }).click();
  const response = await started;
  expect(response.status()).toBe(202);
  return await response.json() as { id: string; status: string };
}

async function waitForRun(page: Page, request: APIRequestContext, runId: string) {
  await expect.poll(async () => {
    const response = await request.get('/api/v1/runs/' + encodeURIComponent(runId), { headers: { Origin: origin } });
    if (!response.ok()) return 'missing';
    return ((await response.json()) as { status: string }).status;
  }, { timeout: 90_000, intervals: [250, 500, 1000] }).toBe('completed');
  await expect(page.locator('.streaming-message')).toHaveCount(0, { timeout: 30_000 });
}

test('Space M004 saves a mock-provider response as a reachable page', async ({ page, request }) => {
  test.setTimeout(150_000);
  const run = Date.now().toString(36) + '-' + Math.random().toString(16).slice(2, 8);
  const connectionName = 'M004 mock ' + run;

  await request.post(mockRoot + '/__test/reset');
  await createConnection(request, connectionName);
  await createChat(page, request);
  await chooseModel(page, connectionName, 'fixture-model');

  const runResponse = await send(page, 'Give a short answer for the Save as page test.');
  await waitForRun(page, request, runResponse.id);

  const assistant = page.locator('.message--assistant').last();
  await expect(assistant).toBeVisible({ timeout: 30_000 });
  const originalMessage = await assistant.locator('.message-bubble').innerText();
  expect(originalMessage.trim().length).toBeGreaterThan(0);
  const createResponse = page.waitForResponse(response =>
    response.request().method() === 'POST' && response.url().endsWith('/api/v1/pages')
  );
  await assistant.getByRole('button', { name: 'Save as page' }).click();
  const createdResponse = await createResponse;
  expect(createdResponse.status()).toBe(201);
  const result = await createdResponse.json() as {
    id?: string;
    title?: string;
    revision?: number;
    page?: { id: string; title: string; revision: number };
  };
  const created = result.page ?? {
    id: result.id ?? '',
    title: result.title ?? '',
    revision: result.revision ?? 0
  };
  expect(created.id).toBeTruthy();
  expect(created.title).toBeTruthy();

  const notice = assistant.getByRole('region', { name: 'Page saved in Pages' });
  await expect(notice).toBeVisible();
  await expect(notice).toContainText(created.title);
  await expect(notice).toContainText('Revision ' + created.revision);
  await expect(notice).toContainText('in Pages');
  const pageLink = notice.getByRole('link', { name: created.title, exact: true });
  const href = '#/space/pages/' + encodeURIComponent(created.id);
  await expect(pageLink).toHaveAttribute('href', href);
  await expect(assistant.locator('.message-bubble')).toContainText(originalMessage);
  await page.screenshot({ path: resolve(evidence, 'space-m004-save-as-page-' + run + '.png'), fullPage: true });

  const storedResponse = await request.get('/api/v1/pages/' + encodeURIComponent(created.id), { headers: { Origin: origin } });
  expect(storedResponse.status()).toBe(200);
  const stored = await storedResponse.json() as { id: string; title: string; body_md: string };
  expect(stored.id).toBe(created.id);
  expect(stored.title).toBe(created.title);
  expect(stored.body_md.trim().length).toBeGreaterThan(0);

  await pageLink.click();
  await expect(page).toHaveURL(/#\/space\/pages\/[^/?]+$/);
  await expect(page.getByRole('region', { name: 'Space' })).toBeVisible();
  await expect(page.getByRole('textbox', { name: 'Page title' })).toHaveValue(created.title);
  await expect(page.getByRole('textbox', { name: 'Markdown editor' })).toHaveValue(stored.body_md);
  expect(page.url()).toContain(href);
});

test('Space M004 page_create returns a path and a URL that opens the page', async ({ page, request }) => {
  test.setTimeout(150_000);
  const run = Date.now().toString(36) + '-' + Math.random().toString(16).slice(2, 8);
  const connectionName = 'M004 create ' + run;

  await request.post(mockRoot + '/__test/reset');
  await createConnection(request, connectionName);
  await createChat(page, request);
  await chooseModel(page, connectionName, 'page-create-model');

  const runResponse = await send(page, 'M004: create a page with the page tool.');
  await waitForRun(page, request, runResponse.id);

  // The fixture echoes the tool result, so the payload the model saw is in
  // the answer: the page id, its path and its URL.
  const assistant = page.locator('.message--assistant').last();
  await expect(assistant).toBeVisible({ timeout: 30_000 });
  const answer = await assistant.locator('.message-bubble').innerText();
  expect(answer).toContain('page_id');
  expect(answer).toContain('"path"');
  expect(answer).toContain('#/space/pages/');

  const payload = JSON.parse(answer.slice(answer.indexOf('{'), answer.lastIndexOf('}') + 1));
  expect(payload.page_id).toBeTruthy();
  expect(payload.title).toBe('M004 created page');
  expect(payload.revision).toBe(1);
  expect(Array.isArray(payload.path)).toBe(true);
  expect(payload.path.length).toBeGreaterThanOrEqual(1);
  expect(payload.path[0].id).toBe(payload.page_id);
  expect(payload.path[0].title).toBe('M004 created page');
  expect(payload.url).toBe('#/space/pages/' + encodeURIComponent(payload.page_id));
  // The URL is a route segment, so it holds exactly one page id.
  expect(payload.url.slice('#/space/pages/'.length).split('/')).toHaveLength(1);

  // The URL the model was given opens the page.
  await page.goto('/' + payload.url);
  await expect(page.getByRole('region', { name: 'Space' })).toBeVisible();
  await expect(page.getByRole('textbox', { name: 'Page title' })).toHaveValue('M004 created page');
  await expect(page.getByRole('textbox', { name: 'Markdown editor' })).toHaveValue(/Created through the page wire/);
  await page.screenshot({ path: resolve(evidence, 'space-m004-page-create-opened-' + run + '.png'), fullPage: true });
});
