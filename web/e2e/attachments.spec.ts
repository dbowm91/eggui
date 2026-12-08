import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { mockProviderUrl } from './test-config';
import { gotoSettings } from './settings-nav';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const mockOrigin = mockProviderUrl;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/attachments/002');
const fixtures = resolve(process.cwd(), 'e2e/fixtures/attachments');

function fixture(name: string) {
  return readFileSync(resolve(fixtures, name));
}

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

async function newBlankChat(page: Page) {
  await page.locator('.sidebar-primary').getByRole('button', { name: 'New chat', exact: true }).click();
  await expect(page).toHaveURL(/#\/chat$/);
}

async function newChat(page: Page) {
  await newBlankChat(page);
  const created = await page.context().request.post('/api/v1/conversations', { headers, data: {} });
  expect(created.status()).toBe(201);
  const conversation = await created.json() as { id: string };
  await page.goto(`/#/chat/${conversation.id}`);
  // The client binds the conversation only after it has applied the route.
  // A message sent before that lands on a conversation the client makes for
  // itself, so wait for the header that marks the route as applied.
  await expect(page.locator('.chat-header')).toBeVisible({ timeout: 30_000 });
  return conversation.id;
}

async function attach(page: Page, name: string, mimeType: string, buffer: Buffer) {
  await page.getByLabel('Attach files').setInputFiles({ name, mimeType, buffer });
}

async function startWithConnection(page: Page, request: APIRequestContext) {
  const connection = await createConnection(request, `Attachments mock ${Date.now()}-${Math.random().toString(16).slice(2, 8)}`);
  await page.goto('/');
  await newChat(page);
  await chooseModel(page, connection.name, 'fixture-model');
  return connection;
}

test('picker stores documents and rejects active content and unsupported containers', async ({ page, request }) => {
  await startWithConnection(page, request);

  let count = 0;
  for (const [name, mime, file] of [
    ['rows.csv', 'text/csv', 'rows.csv'],
    ['notes.md', 'text/markdown', 'notes.md'],
    ['document.docx', 'application/vnd.openxmlformats-officedocument.wordprocessingml.document', 'document.docx'],
    ['sheet.xlsx', 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet', 'sheet.xlsx'],
    ['报告.pdf', 'application/pdf', '报告.pdf'],
    ['rows.json', 'application/json', 'rows.json'],
    ['rows.tsv', 'text/tab-separated-values', 'rows.tsv']
  ] as const) {
    await attach(page, name, mime, fixture(file));
    count += 1;
    await expect(page.locator('.attachment-chip')).toHaveCount(count, { timeout: 30_000 });
  }
  await expect(page.locator('.attachment-chip').first()).toContainText('Ready');
  await expect(page.getByText('State-changing requests must use application/json.')).toHaveCount(0);

  await attach(page, 'drawing.svg', 'image/svg+xml', fixture('drawing.svg'));
  await expect(page.locator('.attachment-upload', { hasText: 'drawing.svg' })).toContainText('HTML, XHTML and SVG are active content');
  await attach(page, 'page.html', 'text/html', fixture('page.html'));
  await expect(page.locator('.attachment-upload', { hasText: 'page.html' })).toContainText('HTML, XHTML and SVG are active content');
  await attach(page, 'bundle.zip', 'application/zip', fixture('bundle.zip'));
  await expect(page.locator('.attachment-upload', { hasText: 'bundle.zip' })).toContainText('ZIP archives are not supported');
  await attach(page, 'malformed.pdf', 'application/pdf', fixture('malformed.pdf'));
  await expect(page.locator('.attachment-upload', { hasText: 'malformed.pdf' })).toContainText('incomplete or damaged');
  await expect(page.locator('.attachment-chip')).toHaveCount(7);

  await page.screenshot({ path: resolve(evidence, 'attachments-picker-desktop.png'), fullPage: true });
  await page.setViewportSize({ width: 390, height: 844 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)).toBe(false);
  await page.screenshot({ path: resolve(evidence, 'attachments-picker-mobile.png'), fullPage: true });
});

test('dropping outside the composer attaches, and unknown image capability blocks the file', async ({ page, request }) => {
  await startWithConnection(page, request);
  const drop = await page.evaluateHandle(() => {
    const transfer = new DataTransfer();
    transfer.items.add(new File(['date,region\n2026-01-01,West\n'], 'dropped.csv', { type: 'text/csv' }));
    return transfer;
  });
  await page.locator('.message-list').dispatchEvent('drop', { dataTransfer: drop });
  await expect(page.locator('.attachment-chip')).toContainText('dropped.csv', { timeout: 15_000 });
  await expect(page).toHaveURL(new RegExp(`#\\/chat\\/[0-9a-f-]+$`));

  const imageDrop = await page.evaluateHandle((base64) => {
    const bytes = Uint8Array.from(atob(base64), character => character.charCodeAt(0));
    const transfer = new DataTransfer();
    transfer.items.add(new File([bytes], 'dropped.png', { type: 'image/png' }));
    return transfer;
  }, fixture('large-image.png').toString('base64'));
  await page.locator('.message-list').dispatchEvent('drop', { dataTransfer: imageDrop });
  await expect(page.locator('.toast', { hasText: 'dropped.png: This model is not marked as accepting images.' })).toBeVisible();
  await expect(page.locator('.attachment-chip')).toHaveCount(1);
  await expect(page.locator('.attachment-chip', { hasText: 'dropped.png' })).toHaveCount(0);

  await page.screenshot({ path: resolve(evidence, 'attachments-drop-unknown-desktop.png'), fullPage: true });
  await page.setViewportSize({ width: 390, height: 844 });
  await page.screenshot({ path: resolve(evidence, 'attachments-drop-unknown-mobile.png'), fullPage: true });
});

test('pasting an image attaches when provider metadata allows images', async ({ page, request }) => {
  const connection = await startWithConnection(page, request);
  await chooseModel(page, connection.name, 'vision-meta-model');
  const paste = fixture('large-image.png').toString('base64');
  await page.locator('#message-draft').evaluate((element, base64) => {
    const bytes = Uint8Array.from(atob(base64), character => character.charCodeAt(0));
    const transfer = new DataTransfer();
    transfer.items.add(new File([bytes], 'pasted.png', { type: 'image/png' }));
    const event = new Event('paste', { bubbles: true, cancelable: true });
    Object.defineProperty(event, 'clipboardData', { value: transfer });
    element.dispatchEvent(event);
  }, paste);
  await expect(page.locator('.attachment-chip')).toContainText('pasted.png', { timeout: 20_000 });
  await expect(page.locator('.attachment-chip')).toContainText('Stored');
});

test('pre-chat attachments, duplicate names and an attachment-only first message', async ({ page, request }) => {
  const connection = await createConnection(request, `Attachments-only mock ${Date.now()}`);
  await page.goto('/');
  await newBlankChat(page);
  await chooseModel(page, connection.name, 'fixture-model');
  const file = fixture('rows.csv');
  await page.route('**/api/v1/attachments', async route => {
    await new Promise(resolveDelay => setTimeout(resolveDelay, 400));
    await route.continue();
  });
  await page.getByLabel('Attach files').setInputFiles([
    { name: 'report.csv', mimeType: 'text/csv', buffer: file },
    { name: 'report.csv', mimeType: 'text/csv', buffer: Buffer.concat([file, Buffer.from('\n')]) }
  ]);
  await expect(page.locator('.attachment-upload')).toHaveCount(2, { timeout: 10_000 });
  await expect(page.locator('.attachment-upload').first()).toContainText('report.csv');
  await expect(page.locator('.attachment-chip')).toHaveCount(2, { timeout: 20_000 });
  await page.unroute('**/api/v1/attachments');
  await expect(page).toHaveURL(/#\/chat$/);
  await page.getByRole('button', { name: 'Send message' }).click();
  await expect(page.locator('.message--user')).toContainText('Attached file: report.csv', { timeout: 15_000 });
  await expect(page.getByText('Response complete.')).toBeVisible({ timeout: 15_000 });
  await expect(page.locator('.message--user .attachment-link')).toHaveCount(2);
  await expect(page.locator('.attachment-chip')).toHaveCount(0);
});

test('a stale pending chip disappears after it is deleted elsewhere', async ({ page, request }) => {
  const connection = await createConnection(request, `Stale mock ${Date.now()}`);
  await page.goto('/');
  const conversationId = await newChat(page);
  await chooseModel(page, connection.name, 'fixture-model');
  await attach(page, 'stale-note.txt', 'text/plain', Buffer.from('stale attachment'));
  await expect(page.locator('.attachment-chip')).toContainText('stale-note.txt');
  const id = await page.evaluate(() => {
    const key = Object.keys(localStorage).find(value => value.startsWith('eggui.attachments.') && value !== 'eggui.attachments.draft');
    return key ? (JSON.parse(localStorage.getItem(key) ?? '[]') as Array<{ id: string }>)[0]?.id : undefined;
  });
  expect(id).toBeTruthy();
  expect((await request.delete(`/api/v1/attachments/${id}`, { headers: { Origin: origin } })).status()).toBe(204);
  // Navigate through the router rather than reloading: selecting the chat must
  // revalidate pending IDs through /meta and drop the missing chip.
  await page.goto('/#/chat');
  await page.goto(`/#/chat/${conversationId}`);
  await expect(page.locator('.attachment-chip')).toHaveCount(0, { timeout: 15_000 });
});

test('blocked provider metadata and owner overrides change the image option without a restart', async ({ page, request }) => {
  const connection = await createConnection(request, `Capability mock ${Date.now()}`);
  await page.goto('/');
  await newChat(page);
  await chooseModel(page, connection.name, 'text-meta-model');
  await attach(page, 'blocked.png', 'image/png', fixture('large-image.png'));
  await expect(page.locator('.toast', { hasText: 'does not accept images' })).toBeVisible();
  await expect(page.locator('.attachment-chip')).toHaveCount(0);

  await gotoSettings(page, 'data');
  const row = page.locator('.settings-row')
    .filter({ hasText: connection.name })
    .filter({ hasText: 'text-meta-model' })
    .first();
  await expect(row).toContainText('detected: blocked');
  await row.getByLabel('Image capability').selectOption('images_allowed');
  await expect(page.locator('.toast', { hasText: 'Images allowed for this model.' })).toBeVisible();
  await page.goto('/#/chat');
  await chooseModel(page, connection.name, 'text-meta-model');
  await attach(page, 'allowed.png', 'image/png', fixture('large-image.png'));
  await expect(page.locator('.attachment-chip')).toContainText('allowed.png', { timeout: 20_000 });
  await expect(page.locator('.toast', { hasText: 'does not accept images' })).toHaveCount(0, { timeout: 8_000 });
  await expect(page.locator('.toast', { hasText: 'Images allowed for this model.' })).toHaveCount(0, { timeout: 8_000 });
  const composer = page.locator('.composer');
  await composer.screenshot({ path: resolve(evidence, 'attachments-owner-override-desktop.png') });
  await page.setViewportSize({ width: 390, height: 844 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)).toBe(false);
  await composer.screenshot({ path: resolve(evidence, 'attachments-owner-override-mobile.png') });
});

// Library M001 intentionally supersedes the M002 assertion that deleting a
// conversation frees its sent file. The sent file is now a Library asset, so
// the delete keeps both the row and the bytes; the replacement references are
// `library.spec.ts` (asset survives a source-chat delete) and the store test
// `library_capture_favorite_trash_purge_and_storage_are_reference_safe`. A
// dropped-never-sent upload is still reclaimed after the metadata TTL by
// `storage_summary_and_pruning_retain_referenced_objects`.
test('storage panel reports usage and a sent file survives its conversation delete', async ({ page, request }) => {
  const connection = await createConnection(request, `Storage mock ${Date.now()}`);
  const fileName = `storage-note-${Date.now()}.txt`;
  await page.goto('/');
  await newChat(page);
  await chooseModel(page, connection.name, 'fixture-model');
  await attach(page, fileName, 'text/plain', Buffer.from('storage fixture'));
  await expect(page.locator('.attachment-chip')).toHaveCount(1, { timeout: 30_000 });
  await expect(page.locator('.attachment-chip').filter({ hasText: 'Reading…' }))
    .toHaveCount(0, { timeout: 30_000 });
  await page.locator('#message-draft').fill('Send the storage fixture');
  await page.getByRole('button', { name: 'Send message' }).click();
  await expect(page.getByText('Response complete.')).toBeVisible({ timeout: 15_000 });

  await gotoSettings(page, 'data');
  const storage = page.locator('section[aria-labelledby="storage-title"]');
  await expect(storage).toContainText('Attachment objects');
  await expect(storage).toContainText('objects');
  await storage.scrollIntoViewIfNeeded();
  const libraryEvidence = resolve(process.cwd(), '../plans/closure/library/001');
  await storage.screenshot({ path: resolve(libraryEvidence, 'm002-settings-storage-desktop.png') });
  await page.setViewportSize({ width: 390, height: 844 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)).toBe(false);
  await storage.scrollIntoViewIfNeeded();
  await storage.screenshot({ path: resolve(libraryEvidence, 'm002-settings-storage-mobile.png') });
  await page.setViewportSize({ width: 1440, height: 1000 });

  const conversations = await (await request.get('/api/v1/conversations?include_archived=true&limit=100&offset=0')).json() as Array<{ id: string }>;
  expect(conversations.length).toBeGreaterThan(0);
  const before = await (await request.get('/api/v1/attachments/storage')).json() as { objects: number };
  for (const item of conversations) {
    await request.delete(`/api/v1/conversations/${item.id}`, { headers: { Origin: origin } });
  }
  const library = await (await request.get(`/api/v1/library/assets?query=${encodeURIComponent(fileName)}`)).json() as Array<{ attachment_id: string }>;
  expect(library.length).toBe(1);
  await expect.poll(async () => {
    const current = await (await request.get('/api/v1/attachments/storage')).json() as { objects: number };
    return current.objects;
  }, { timeout: 15_000 }).toBe(before.objects);
  const bytes = await request.get(`/api/v1/attachments/${library[0].attachment_id}`, { headers: { Origin: origin } });
  expect(bytes.status()).toBe(200);
  await page.reload();
  await expect(storage).toContainText('Attachment objects', { timeout: 15_000 });
});
