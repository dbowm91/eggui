import { readFileSync } from 'node:fs';
import { mkdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { mockProviderUrl, mockProviderOrigin } from './test-config';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const mockOrigin = mockProviderUrl;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/library/001');
// Library assets are durable across runs by design; a per-run token keeps
// search/filter counts independent of earlier gate runs on the same data dir.
const run = `${Date.now().toString(36)}${Math.random().toString(16).slice(2, 6)}`;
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
  return conversation.id as string;
}

async function attach(page: Page, name: string, mimeType: string, buffer: Buffer) {
  await page.getByLabel('Attach files').setInputFiles({ name, mimeType, buffer });
}

async function openLibrary(page: Page) {
  await page.goto('/#/library');
  await expect(page.getByRole('heading', { name: 'Library', exact: true })).toBeVisible();
  await expect(page.locator('.library-page')).toBeVisible();
}

async function searchLibrary(page: Page, query: string) {
  const input = page.getByRole('searchbox', { name: 'Search Library' });
  await input.fill(query);
  await page.waitForTimeout(350);
}

test.describe.configure({ mode: 'serial' });

test.beforeAll(() => {
  mkdirSync(evidence, { recursive: true });
});

test('Library uploads images, PDFs, CSV and Unicode names; search, filter, favorite and storage work', async ({ page }) => {
  await openLibrary(page);
  await page.getByLabel('Upload to Library').setInputFiles([
    { name: `library-photo-${run}.png`, mimeType: 'image/png', buffer: fixture('large-image.png') },
    { name: `quarterly-${run}.pdf`, mimeType: 'application/pdf', buffer: fixture('valid.pdf') },
    { name: `report-rows-${run}.csv`, mimeType: 'text/csv', buffer: fixture('rows.csv') },
    { name: `报告-总结-${run}.pdf`, mimeType: 'application/pdf', buffer: fixture('报告.pdf') }
  ]);
  for (const name of [`library-photo-${run}.png`, `quarterly-${run}.pdf`, `report-rows-${run}.csv`, `报告-总结-${run}.pdf`]) {
    await expect(page.locator('.library-card', { hasText: name })).toBeVisible({ timeout: 45_000 });
  }
  await expect(page.locator('.library-upload')).toHaveCount(0, { timeout: 20_000 });

  await page.screenshot({ path: resolve(evidence, '01-library-desktop.png'), fullPage: true, animations: 'disabled' });

  await searchLibrary(page, `library-photo-${run}`);
  await expect(page.locator('.library-card img.library-card-thumb')).toHaveCount(1);
  await expect(page.locator('.library-card img.library-card-thumb')).toHaveAttribute('alt', `library-photo-${run}.png`);

  await searchLibrary(page, `报告-总结-${run}`);
  await expect(page.locator('.library-card')).toHaveCount(1);
  await expect(page.locator('.library-card')).toContainText(`报告-总结-${run}.pdf`);
  await searchLibrary(page, `no-such-file-${run}`);
  await expect(page.getByText('No files match these filters.')).toBeVisible();
  await page.getByRole('button', { name: 'Clear filters' }).click();
  await expect(page.locator('.library-card').first()).toBeVisible();
  await expect(page.getByText('No files match these filters.')).toHaveCount(0);
  await searchLibrary(page, `报告-总结-${run}`);
  const kinds = page.locator('.library-kinds');
  await kinds.getByRole('button', { name: 'PDFs', exact: true }).click();
  await expect(page.locator('.library-card')).toHaveCount(1);
  await kinds.getByRole('button', { name: 'All', exact: true }).click();

  const unicodeCard = page.locator('.library-card', { hasText: `报告-总结-${run}.pdf` });
  await unicodeCard.locator('.library-favorite').click();
  await expect(unicodeCard.locator('.library-favorite')).toHaveAttribute('aria-pressed', 'true');
  await page.getByRole('button', { name: 'Favorites', exact: true }).click();
  await expect(page.locator('.library-card')).toHaveCount(1);
  await expect(page.locator('.library-card')).toContainText(`报告-总结-${run}.pdf`);
  await page.getByRole('button', { name: 'Favorites', exact: true }).click();
  await searchLibrary(page, '');

  await page.getByRole('button', { name: 'Storage', exact: true }).click();
  const storage = page.locator('.library-storage');
  await expect(storage).toBeVisible();
  await page.waitForTimeout(250);
  await expect(storage).toContainText('All attachment objects');
  await expect(storage).toContainText('512');
  await expect(storage).toContainText('Trashed files count toward storage');
  await page.screenshot({ path: resolve(evidence, '02-storage-desktop.png'), animations: 'disabled' });
  await page.getByRole('button', { name: 'Close storage' }).click();

  await page.setViewportSize({ width: 390, height: 844 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)).toBe(false);
  await page.screenshot({ path: resolve(evidence, '03-library-mobile.png'), fullPage: true, animations: 'disabled' });
  await page.setViewportSize({ width: 1280, height: 900 });
});

test('a sent file is saved once, reuses without upload, and survives chat deletion and a purge', async ({ page, request }) => {
  const connection = await createConnection(request, `Library sent mock ${Date.now()}`);
  await page.goto('/');
  const sourceConversation = await newChat(page);
  await chooseModel(page, connection.name, 'fixture-model');
  await attach(page, `lifecycle-rows-${run}.csv`, 'text/csv', fixture('rows.csv'));
  await expect(page.locator('.attachment-chip', { hasText: `lifecycle-rows-${run}.csv` })).toContainText('Ready', { timeout: 20_000 });
  await page.locator('#message-draft').fill('Send the library lifecycle fixture');
  await page.getByRole('button', { name: 'Send message' }).click();
  await expect(page.getByText('Response complete.')).toBeVisible({ timeout: 20_000 });

  const saved = await (await request.get(`/api/v1/library/assets?query=lifecycle-rows-${run}.csv`)).json() as Array<{
    id: string;
    attachment_id: string;
    title: string;
    origin: string;
    source_conversation_id: string | null;
  }>;
  expect(saved).toHaveLength(1);
  expect(saved[0].origin).toBe('uploaded');
  expect(saved[0].source_conversation_id).toBe(sourceConversation);

  await openLibrary(page);
  await searchLibrary(page, `lifecycle-rows-${run}.csv`);
  await expect(page.locator('.library-card')).toHaveCount(1);
  await page.locator('.library-card-open').first().click();
  const detail = page.locator('.library-detail');
  await expect(detail).toBeVisible();
  await expect(detail).toContainText(`lifecycle-rows-${run}.csv`);
  await expect(detail).toContainText('Send the library lifecycle fixture');
  await page.screenshot({ path: resolve(evidence, '04-detail-desktop.png'), animations: 'disabled' });
  await page.keyboard.press('Escape');
  await expect(detail).toHaveCount(0);

  // Add the saved file to a new chat without re-uploading.
  await page.goto('/');
  const targetConversation = await newChat(page);
  await chooseModel(page, connection.name, 'fixture-model');
  await page.getByRole('button', { name: 'Tools and attachments' }).click();
  const tools = page.getByRole('menu');
  await expect(tools).toContainText('Add from library');
  await tools.getByText('Add from library').click();
  const picker = page.locator('.library-picker');
  await expect(picker).toBeVisible();
  await picker.locator('.library-picker-row', { hasText: `lifecycle-rows-${run}.csv` }).click();
  await page.screenshot({ path: resolve(evidence, '05-add-from-library-desktop.png'), animations: 'disabled' });
  await picker.getByRole('button', { name: 'Attach 1' }).click();
  await expect(picker).toHaveCount(0);
  const chip = page.locator('.attachment-chip', { hasText: `lifecycle-rows-${run}.csv` });
  await expect(chip).toContainText('Saved');
  await expect(page.locator('.attachment-upload')).toHaveCount(0);

  // Removing the chip keeps the saved asset.
  await chip.getByRole('button', { name: `Remove lifecycle-rows-${run}.csv` }).click();
  await expect(page.locator('.attachment-chip')).toHaveCount(0);
  await openLibrary(page);
  await searchLibrary(page, `lifecycle-rows-${run}.csv`);
  await expect(page.locator('.library-card')).toHaveCount(1);

  // Use in chat: attach and send from the Library detail.
  await page.locator('.library-card-open').first().click();
  await page.getByRole('button', { name: 'Use in chat' }).click();
  await expect(page).toHaveURL(new RegExp(`#\\/chat\\/${targetConversation}$`));
  await expect(page.locator('.attachment-chip', { hasText: `lifecycle-rows-${run}.csv` })).toContainText('Saved');
  await page.locator('#message-draft').fill('Send the reused library file');
  await page.getByRole('button', { name: 'Send message' }).click();
  await expect(page.getByText('Response complete.')).toBeVisible({ timeout: 20_000 });
  await expect(page.locator('.message--user .attachment-link')).toHaveCount(1);

  // Deleting the source chat keeps the asset; provenance ids clear, so the
  // uploaded file reads as not coming from a chat (owner decision, M030).
  expect((await request.delete(`/api/v1/conversations/${sourceConversation}`, { headers })).status()).toBe(204);
  await openLibrary(page);
  await searchLibrary(page, `lifecycle-rows-${run}.csv`);
  await expect(page.locator('.library-card')).toHaveCount(1);
  await page.locator('.library-card-open').first().click();
  await expect(page.locator('.library-detail')).toContainText('Not from a chat');
  await expect(page.locator('.library-detail')).not.toContainText('Source chat deleted');
  await page.waitForTimeout(250);
  await page.screenshot({ path: resolve(evidence, '06-source-deleted-desktop.png'), animations: 'disabled' });
  await page.keyboard.press('Escape');

  // Trash, restore, then delete forever while a message still needs the bytes.
  const confirmButton = (name: string) => page.locator('[data-alert-dialog-action]').filter({ hasText: name });
  await page.locator('.library-card-open').first().click();
  await page.getByRole('button', { name: 'Move to trash' }).click();
  await confirmButton('Move to trash').click();
  await expect(page.locator('.library-card')).toHaveCount(0);
  await page.getByRole('button', { name: 'Trash', exact: true }).click();
  await expect(page.locator('.library-card')).toHaveCount(1);
  await page.locator('.library-card-open').first().click();
  await page.getByRole('button', { name: 'Restore', exact: true }).click();
  await expect(page.locator('.library-card')).toHaveCount(0);
  await page.getByRole('button', { name: 'Trash', exact: true }).click();
  await searchLibrary(page, `lifecycle-rows-${run}.csv`);
  await expect(page.locator('.library-card')).toHaveCount(1);
  await page.locator('.library-card-open').first().click();
  await page.getByRole('button', { name: 'Move to trash' }).click();
  await confirmButton('Move to trash').click();
  await page.getByRole('button', { name: 'Trash', exact: true }).click();
  await searchLibrary(page, `lifecycle-rows-${run}.csv`);
  await expect(page.locator('.library-card')).toHaveCount(1);
  await page.locator('.library-card-open').first().click();
  await page.getByRole('button', { name: 'Delete forever' }).click();
  await confirmButton('Delete forever').click();
  await expect(page.locator('.toast--success', { hasText: 'Deleted forever.' })).toBeVisible();
  await expect(page.locator('.library-card')).toHaveCount(0);

  // The message keeps working: the attachment bytes were not purged.
  await page.goto(`/#/chat/${targetConversation}`);
  const link = page.locator('.message--user .attachment-link').first();
  await expect(link).toBeVisible();
  const href = await link.getAttribute('href');
  expect(href).toBeTruthy();
  const download = await request.get(href!, { headers });
  expect(download.status()).toBe(200);

  // Empty trash removes a Library-only upload completely.
  await openLibrary(page);
  await page.getByRole('button', { name: 'Trash', exact: true }).click();
  await searchLibrary(page, '');
  await page.getByLabel('Upload to Library').setInputFiles([
    { name: `trash-me-${run}.md`, mimeType: 'text/markdown', buffer: fixture('notes.md') }
  ]);
  await searchLibrary(page, `trash-me-${run}.md`);
  await expect(page.locator('.library-card')).toHaveCount(1);
  await page.locator('.library-card-open').first().click();
  await page.getByRole('button', { name: 'Move to trash' }).click();
  await confirmButton('Move to trash').click();
  await page.getByRole('button', { name: 'Storage', exact: true }).click();
  await page.getByRole('button', { name: 'Empty trash', exact: true }).first().click();
  await confirmButton('Empty trash').click();
  await expect(page.locator('.toast--success', { hasText: /Deleted 1 file forever|Trash is already empty/ })).toBeVisible();
  await page.getByRole('button', { name: 'Close storage' }).click();
  await expect(page.locator('.library-card')).toHaveCount(0);
  await page.getByRole('button', { name: 'Trash', exact: true }).click();
  await expect(page.getByText('Trash is empty.')).toBeVisible();
});

test('research report exports appear as generated assets and Save to Library is idempotent', async ({ page, request }) => {
  test.setTimeout(120_000);
  await request.post(`${mockProviderOrigin}/__test/reset`);
  const connection = await createConnection(request, `Library research mock ${Date.now()}`);
  await page.goto('/');
  const conversationId = await newChat(page);
  await chooseModel(page, connection.name, 'fixture-model');
  await page.locator('#message-draft').fill('@deepresearch Compare fixture library report sources');
  await page.getByRole('button', { name: 'Send message' }).click();
  const paper = page.locator('.message--assistant .research-paper-card');
  await expect(paper).toContainText('Fixture Academic Research Report', { timeout: 90_000 });

  const latest = await (await request.get(`/api/v1/conversations/${conversationId}/latest-run`)).json() as { id: string };
  const generated = await (await request.get('/api/v1/library/assets?origin=generated&limit=100')).json() as Array<{
    id: string;
    attachment_id: string;
    title: string;
    kind: string;
    source_run_id: string | null;
  }>;
  const mine = generated.filter(asset => asset.source_run_id === latest.id);
  expect(mine).toHaveLength(2);
  const pdfAsset = mine.find(asset => asset.kind === 'pdf')!;
  const markdownAsset = mine.find(asset => asset.kind === 'text')!;
  expect(pdfAsset.title).toBe('Fixture Academic Research Report');
  expect(pdfAsset.attachment_id).toBeTruthy();
  expect(markdownAsset.title).toBe('Fixture Academic Research Report (Markdown)');
  expect(markdownAsset.attachment_id).not.toBe(pdfAsset.attachment_id);

  const save = page.getByRole('button', { name: 'Save to Library' });
  await save.click();
  await expect(page.locator('.toast', { hasText: 'Already in Library.' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Saved to Library' })).toBeVisible();
  await page.getByRole('button', { name: 'Saved to Library' }).click();
  await expect(page.locator('.toast', { hasText: 'Already in Library.' })).toHaveCount(1);

  await openLibrary(page);
  await page.getByRole('button', { name: 'Generated', exact: true }).click();
  const pdfCard = page.locator('.library-card').filter({ hasText: 'PDF ·' }).first();
  await expect(pdfCard).toContainText('Fixture Academic Research Report');
  await page.screenshot({ path: resolve(evidence, '07-generated-desktop.png'), fullPage: true, animations: 'disabled' });
  await pdfCard.locator('.library-card-open').click();
  await expect(page.locator('.library-detail')).toContainText('Generated');
  await expect(page.locator('.library-detail')).toContainText('Compare fixture library report sources');
  await page.keyboard.press('Escape');

  const after = await (await request.get('/api/v1/library/assets?origin=generated&limit=100')).json() as Array<{ source_run_id: string | null }>;
  expect(after.filter(asset => asset.source_run_id === latest.id)).toHaveLength(2);
});

test('the Library detail traps focus, closes on Escape and restores the card focus on mobile', async ({ page }) => {
  await openLibrary(page);
  await expect(page.locator('.library-card-open').first()).toBeVisible();
  const card = page.locator('.library-card-open').first();
  await card.focus();
  await page.keyboard.press('Enter');
  const detail = page.locator('.library-detail');
  await expect(detail).toBeVisible();
  // Focus moves on the dialog's mount tick; poll instead of sampling once.
  await expect.poll(() => page.evaluate(() => Boolean(document.activeElement?.closest('.library-detail'))), { timeout: 5_000 }).toBe(true);
  await page.keyboard.press('Escape');
  await expect(detail).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => Boolean(document.activeElement?.classList.contains('library-card-open'))), { timeout: 5_000 }).toBe(true);

  await page.setViewportSize({ width: 390, height: 844 });
  await page.locator('.library-card-open').first().click();
  await expect(page.locator('.library-detail')).toBeVisible();
  await page.waitForTimeout(250);
  expect(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)).toBe(false);
  await page.screenshot({ path: resolve(evidence, '08-detail-mobile.png'), animations: 'disabled' });
  await page.setViewportSize({ width: 1280, height: 900 });
});
