import { mkdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { mockProviderUrl } from './test-config';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const mockOrigin = mockProviderUrl;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/attachments/005');
// A per-run title keeps the Library search and card assertion independent of
// earlier gate runs on the same data directory.
const run = `${Date.now().toString(36)}${Math.random().toString(16).slice(2, 6)}`;
const title = `Quarterly status ${run}`;

async function createConnection(request: APIRequestContext, name: string) {
  const created = await request.post('/api/v1/connections', {
    headers,
    data: { name, base_url: mockOrigin }
  });
  expect(created.status()).toBe(201);
  return await created.json() as { id: string; name: string };
}

async function openModelPicker(page: Page) {
  await page.locator('.model-picker-trigger').click();
  await expect(page.locator('.model-picker-content')).toBeVisible();
}

async function chooseModel(page: Page, connectionName: string, modelId: string) {
  await openModelPicker(page);
  const picker = page.locator('.model-picker-content');
  const connections = picker.locator('.model-picker-connections button');
  await expect(connections.first()).toBeVisible();
  const connection = connections.filter({ hasText: connectionName }).first();
  await (await connection.count() ? connection : connections.first()).dispatchEvent('click');
  const option = picker.locator('.model-option').filter({ hasText: modelId }).first();
  await expect(option).toBeVisible({ timeout: 15_000 });
  await option.dispatchEvent('click');
  await expect(picker).toHaveCount(0);
}

async function newChat(page: Page) {
  await page.locator('.sidebar-primary').getByRole('button', { name: 'New chat', exact: true }).click();
  await expect(page).toHaveURL(/#\/chat$/);
  const created = await page.context().request.post('/api/v1/conversations', { headers, data: {} });
  expect(created.status()).toBe(201);
  const conversation = await created.json() as { id: string };
  await page.goto(`/#/chat/${conversation.id}`);
  // The client binds the conversation only after it has applied the route.
  // A message sent before that lands on a conversation the client makes for
  // itself, so wait for the header that marks the route as applied.
  await expect(page.locator('.chat-header')).toBeVisible({ timeout: 30_000 });
  return conversation.id as string;
}

async function startWithDocumentModel(page: Page, request: APIRequestContext) {
  const connection = await createConnection(
    request,
    `M005 mock ${Date.now()}-${Math.random().toString(16).slice(2, 8)}`
  );
  await page.goto('/');
  await newChat(page);
  await chooseModel(page, connection.name, 'document-model');
  return connection;
}

async function openLibrary(page: Page) {
  await page.goto('/#/library');
  await expect(page.getByRole('heading', { name: 'Library', exact: true })).toBeVisible();
  await expect(page.locator('.library-page')).toBeVisible();
}

test.describe.configure({ mode: 'serial' });

test.beforeAll(() => {
  mkdirSync(evidence, { recursive: true });
});

test('a generated DOCX renders a card, downloads and appears in the Library', async ({ page, request }) => {
  await startWithDocumentModel(page, request);
  await page.locator('#message-draft').fill(`Please write a status report token-${run}`);
  await page.getByRole('button', { name: 'Send message' }).click();

  const card = page.locator('.document-card');
  await expect(card).toBeVisible({ timeout: 30_000 });
  await expect(card).toContainText(title);
  await expect(card).toContainText('Word document');
  await expect(card.locator('.document-download')).toHaveAttribute(
    'aria-label',
    `Download ${title}`
  );
  await expect(card.locator('.document-warnings li')).toHaveCount(0);

  const href = await card.locator('.document-download').getAttribute('href');
  expect(href).toMatch(/^\/api\/v1\/attachments\/[0-9a-f-]{36}$/);
  const downloaded = await request.get(href!);
  expect(downloaded.status()).toBe(200);
  const bytes = await downloaded.body();
  expect(bytes.length).toBeGreaterThan(100);
  expect(bytes.subarray(0, 4).toString('binary')).toBe('PK\u0003\u0004');

  const dismiss = page.getByRole('button', { name: 'Dismiss notification' });
  if (await dismiss.count()) await dismiss.click();
  await page.screenshot({
    path: resolve(evidence, 'm005-document-card-desktop.png'),
    fullPage: true,
    animations: 'disabled'
  });

  // The card is a persisted part, not only live stream state.
  await page.reload();
  await expect(page.locator('.document-card')).toContainText(title);

  await openLibrary(page);
  const search = page.getByRole('searchbox', { name: 'Search Library' });
  await search.fill(title);
  await page.waitForTimeout(400);
  const asset = page.locator('.library-card').filter({ hasText: title }).first();
  await expect(asset).toBeVisible({ timeout: 15_000 });
  await expect(asset).toContainText('Document');
  await page.screenshot({
    path: resolve(evidence, 'm005-library-desktop.png'),
    fullPage: true,
    animations: 'disabled'
  });
});

test('the generated document survives a conversation delete in the Library', async ({ page, request }) => {
  await startWithDocumentModel(page, request);
  await page.locator('#message-draft').fill(`Please write a status report token-${run}b`);
  await page.getByRole('button', { name: 'Send message' }).click();
  const conversationId = page.url().split('/').pop()!;
  const card = page.locator('.document-card');
  await expect(card).toContainText(`Quarterly status ${run}b`, { timeout: 30_000 });

  const deleted = await request.delete(`/api/v1/conversations/${conversationId}`, { headers });
  expect(deleted.status()).toBe(204);

  await openLibrary(page);
  const search = page.getByRole('searchbox', { name: 'Search Library' });
  await search.fill(`Quarterly status ${run}b`);
  await page.waitForTimeout(400);
  await expect(
    page.locator('.library-card').filter({ hasText: `Quarterly status ${run}b` }).first()
  ).toBeVisible({ timeout: 15_000 });
});
