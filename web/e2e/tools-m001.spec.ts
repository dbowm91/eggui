import { mkdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { mockProviderUrl } from './test-config';
import { gotoSettings } from './settings-nav';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const mockOrigin = mockProviderUrl;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/tools/001');
const run = `${Date.now().toString(36)}${Math.random().toString(16).slice(2, 6)}`;

type ChatRequest = {
  messages: Array<{ role: string; content?: unknown }>;
  tools?: Array<{ function?: { name?: string } }>;
};

function toolNames(body: ChatRequest): string[] {
  return Array.isArray(body.tools)
    ? body.tools.map(tool => tool.function?.name ?? '').filter(Boolean)
    : [];
}

async function resetTools(request: APIRequestContext) {
  const response = await request.post('/api/v1/tools/reset', { headers });
  expect(response.status()).toBe(200);
}

async function createConnection(request: APIRequestContext, name: string) {
  const created = await request.post('/api/v1/connections', {
    headers,
    data: { name, base_url: mockOrigin }
  });
  expect(created.status()).toBe(201);
  return await created.json() as { id: string; name: string };
}

/** Chat M014: the catalog opens closed, so a category control is one
 * interaction away from the rows it holds. */
async function openCategory(page: Page, category: string) {
  await page.locator('.tools-group-button[data-group="' + category + '"]').click();
  await expect(page.locator('#tools-group-' + category)).toBeVisible();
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

async function newChat(page: Page, request: APIRequestContext) {
  await page.locator('.sidebar-primary').getByRole('button', { name: 'New chat', exact: true }).click();
  await expect(page).toHaveURL(/#\/chat$/);
  const created = await request.post('/api/v1/conversations', { headers, data: {} });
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
    `M001 tools ${Date.now()}-${Math.random().toString(16).slice(2, 8)}`
  );
  await page.goto('/');
  await newChat(page, request);
  await chooseModel(page, connection.name, 'document-model');
  return connection;
}

async function send(page: Page, text: string) {
  await page.locator('#message-draft').fill(text);
  await page.getByRole('button', { name: 'Send message' }).click();
}

test.describe.configure({ mode: 'serial' });

test.beforeAll(() => {
  mkdirSync(evidence, { recursive: true });
});

test.afterAll(async ({ request }) => {
  // Leave the shared data directory at the defaults for every later spec.
  await resetTools(request);
});

test('the tools page disables a tool and the next run cannot call it', async ({ page, request }) => {
  await resetTools(request);
  await gotoSettings(page, 'tools');
  await expect(page.getByRole('heading', { name: 'Tool catalog', exact: true })).toBeVisible();
  // Chat M014: one interaction puts the Documents rows on screen.
  await openCategory(page, 'documents');
  const summary = page.locator('.tools-summary strong');
  const before = await summary.innerText();
  const match = before.match(/(\d+) of (\d+) active for a new chat/);
  expect(match).not.toBeNull();
  const [, activeBefore, total] = match!;

  const row = page.locator('.tools-row').filter({ hasText: 'Write a document' }).first();
  await expect(row).toContainText('write_document');
  await expect(row).toContainText('DOCX');
  const toggle = row.getByLabel('Enable Write a document');
  await expect(toggle).toBeChecked();
  await page.screenshot({
    path: resolve(evidence, 'm001-tools-page-enabled.png'),
    fullPage: true,
    animations: 'disabled'
  });

  await toggle.click();
  await expect(toggle).not.toBeChecked();
  await expect(row).toContainText('Off');
  await expect(summary).toHaveText(
    `${Number(activeBefore) - 1} of ${total} active for a new chat`
  );
  await page.screenshot({
    path: resolve(evidence, 'm001-tools-page-disabled.png'),
    fullPage: true,
    animations: 'disabled'
  });

  // The setting survives a reload: the server is the source of truth.
  await page.reload();
  await openCategory(page, 'documents');
  const reloaded = page.locator('.tools-row').filter({ hasText: 'Write a document' }).first();
  await expect(reloaded.getByLabel('Enable Write a document')).not.toBeChecked();

  // Ask the agent for a document. The disabled tool must be absent from the
  // provider request, so the mock cannot call it.
  await startWithDocumentModel(page, request);
  await send(page, `Please write a status report token-${run}`);
  await expect(page.getByText('Document tools are not available for this run.')).toBeVisible({
    timeout: 30_000
  });
  const request1 = await request.get(`${mockProviderUrl.replace(/\/v1$/, '')}/__test/last-request`);
  const body1 = await request1.json() as ChatRequest;
  expect(toolNames(body1)).not.toContain('write_document');
  expect(toolNames(body1)).toContain('edit_document');
  await page.screenshot({
    path: resolve(evidence, 'm001-disabled-run-without-tool.png'),
    fullPage: true,
    animations: 'disabled'
  });

  // Re-enable and confirm the next run has it.
  await gotoSettings(page, 'tools');
  await openCategory(page, 'documents');
  const reenabledRow = page.locator('.tools-row').filter({ hasText: 'Write a document' }).first();
  await reenabledRow.getByLabel('Enable Write a document').click();
  await expect(reenabledRow.getByLabel('Enable Write a document')).toBeChecked();
  await expect(page.locator('.tools-summary strong')).toHaveText(before);

  await startWithDocumentModel(page, request);
  await send(page, `Please write a status report token-${run}b`);
  const card = page.locator('.document-card');
  await expect(card).toBeVisible({ timeout: 30_000 });
  await expect(card).toContainText(`Quarterly status ${run}b`);
  const request2 = await request.get(`${mockProviderUrl.replace(/\/v1$/, '')}/__test/last-request`);
  const body2 = await request2.json() as ChatRequest;
  expect(toolNames(body2)).toContain('write_document');
  await page.screenshot({
    path: resolve(evidence, 'm001-enabled-run-with-tool.png'),
    fullPage: true,
    animations: 'disabled'
  });
});
