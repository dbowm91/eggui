import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { mockProviderOrigin, mockProviderUrl } from './test-config';
import { gotoSettings } from './settings-nav';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const memoryEvidence = resolve(process.cwd(), '../plans/closure/memory/001/screenshots');
const policyEvidence = resolve(process.cwd(), '../plans/closure/memory/002/screenshots');
const privacyEvidence = resolve(process.cwd(), '../plans/closure/memory/003/screenshots');

async function clearConversations(request: APIRequestContext) {
  const prior = await (await request.get('/api/v1/conversations?include_archived=true&limit=100&offset=0')).json() as Array<{ id: string }>;
  for (const item of prior) {
    await request.delete(`/api/v1/conversations/${item.id}`, { headers: { Origin: origin } });
  }
}

async function clearMemory(request: APIRequestContext) {
  await request.post('/api/v1/memories/clear', { headers, data: { scope: 'global' } });
  const folders = await (await request.get('/api/v1/folders')).json() as Array<{ id: string }>;
  for (const folder of folders) {
    await request.post('/api/v1/memories/clear', { headers, data: { scope: 'project', folder_id: folder.id } });
  }
}

async function createConnection(request: APIRequestContext, name: string) {
  const created = await request.post('/api/v1/connections', {
    headers,
    data: { name, base_url: mockProviderUrl }
  });
  expect(created.status()).toBe(201);
  return await created.json() as { id: string; name: string };
}

async function chooseModel(page: Page, connectionName: string, modelId: string) {
  await page.locator('.model-picker-trigger').click();
  const picker = page.locator('.model-picker-content');
  const connection = picker.locator('.model-picker-connections').getByRole('button', { name: connectionName, exact: true });
  if (await connection.count()) await connection.click();
  const option = picker.locator('.model-option').filter({ hasText: modelId }).first();
  await expect(option).toBeVisible({ timeout: 15_000 });
  await option.click();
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
  return conversation.id;
}

async function send(page: Page, prompt: string) {
  await page.locator('#message-draft').fill(prompt);
  await page.locator('#message-draft').press('Enter');
  await expect(page.getByText('Response complete.')).toBeVisible({ timeout: 15_000 });
  await expect(page.locator('.message-list')).toContainText('streamed fixture', { timeout: 10_000 });
}

test.beforeEach(async ({ request }) => {
  await mkdir(memoryEvidence, { recursive: true });
  await mkdir(policyEvidence, { recursive: true });
  await mkdir(privacyEvidence, { recursive: true });
  await request.post(`${mockProviderOrigin}/__test/reset`);
  await request.patch('/api/v1/settings', {
    headers,
    data: {
      memory_enabled: true,
      memory_auto_capture: false,
      memory_sensitive_auto_capture: false,
      web_search_enabled: false
    }
  });
  await clearConversations(request);
  await clearMemory(request);
});

test('scoped memory can be taught, used, edited, and deleted', async ({ page, request }) => {
  test.setTimeout(120_000);
  const connection = await createConnection(request, `Memory browser ${Date.now()}`);
  const folder = await (await request.post('/api/v1/folders', {
    headers,
    data: { name: `Browser project ${Date.now()}` }
  })).json() as { id: string; name: string };
  const projectMemory = await request.post('/api/v1/memories', {
    headers,
    data: {
      scope: 'project',
      folder_id: folder.id,
      kind: 'decision',
      title: 'Project browser database',
      content: 'The browser project uses PostgreSQL for evidence.',
      pinned: false
    }
  });
  expect(projectMemory.status()).toBe(201);

  await gotoSettings(page, 'memory');
  await expect(page.getByRole('heading', { name: 'Memory', exact: true, level: 2 })).toBeVisible();
  const addMemory = page.getByRole('button', { name: 'Add memory' }).first();
  await addMemory.focus();
  await page.keyboard.press('Enter');
  const editor = page.getByRole('dialog');
  await expect(editor.getByText('Add memory')).toBeVisible();
  await editor.getByLabel('Title').fill('Concise browser preference');
  await editor.getByLabel('Memory content').fill('The owner prefers concise answers about browser verification.');
  await editor.getByRole('button', { name: 'Save memory' }).click();
  const globalItem = page.locator('.memory-item').filter({ hasText: 'Concise browser preference' });
  await expect(globalItem).toBeVisible();
  await expect(globalItem).toContainText('Global');

  const projectRow = page.locator('.memory-project-item').filter({ hasText: folder.name });
  await expect(projectRow).toBeVisible();
  const memoryMode = projectRow.getByLabel(`Memory mode for ${folder.name}`);
  // A new project inherits global memory until the owner opts into isolation.
  await expect(memoryMode).toHaveValue('inherit_global');
  await expect(projectRow).toContainText('Inherited global');
  await memoryMode.selectOption('project_only');
  await expect(memoryMode).toHaveValue('project_only');
  await expect(projectRow).toContainText('Project only');
  await memoryMode.selectOption('inherit_global');
  await expect(memoryMode).toHaveValue('inherit_global');
  await expect(projectRow).toContainText('Inherited global');
  await page.screenshot({ path: resolve(policyEvidence, 'memory-settings-desktop.png'), fullPage: true });

  // Project chat retrieves project memory and inherited global memory.
  const conversation = await (await request.post('/api/v1/conversations', { headers, data: {} })).json() as { id: string };
  await request.put(`/api/v1/conversations/${conversation.id}/folder`, { headers, data: { folder_id: folder.id } });
  await page.goto(`/#/chat/${conversation.id}`);
  await chooseModel(page, connection.name, 'fixture-model');
  await send(page, 'browser evidence PostgreSQL concise');
  const disclosure = page.locator('.memory-disclosure');
  await expect(disclosure).toBeVisible();
  await expect(disclosure.locator('summary')).toContainText('Used');
  await expect(disclosure).toContainText('Project browser database');
  await expect(disclosure).toContainText('Concise browser preference');
  await expect(disclosure.locator('summary')).toContainText('Inherited global');
  await page.screenshot({ path: resolve(memoryEvidence, 'memory-disclosure-desktop.png'), fullPage: true });

  // A global chat never sees the project item.
  await page.goto('/#/chat');
  const globalConversation = await newChat(page);
  await chooseModel(page, connection.name, 'fixture-model');
  await send(page, 'browser evidence PostgreSQL concise');
  const globalDisclosure = page.locator('.memory-disclosure');
  await expect(globalDisclosure).toContainText('Concise browser preference');
  await expect(globalDisclosure).not.toContainText('Project browser database');

  // Edit and delete the global item from Settings.
  await gotoSettings(page, 'memory');
  await expect(globalItem).toBeVisible();
  await globalItem.getByRole('button', { name: 'Edit' }).click();
  const editDialog = page.getByRole('dialog');
  await editDialog.getByLabel('Memory content').fill('The owner prefers concise, dated browser verification answers.');
  await editDialog.getByRole('button', { name: 'Save changes' }).click();
  await expect(page.locator('.memory-item').filter({ hasText: 'concise, dated browser verification' })).toBeVisible();
  await expect(page.locator('.memory-item').filter({ hasText: 'Owner-edited' })).toBeVisible();
  await page.screenshot({ path: resolve(memoryEvidence, 'memory-owner-edited-desktop.png'), fullPage: true });

  const editedItem = page.locator('.memory-item').filter({ hasText: 'Concise browser preference' });
  await editedItem.getByRole('button', { name: 'Delete' }).click();
  await page.getByRole('button', { name: 'Delete memory' }).click();
  await expect(page.locator('.memory-item').filter({ hasText: 'Concise browser preference' })).toHaveCount(0);

  // Pause/resume and rebuild remain usable.
  const pause = page.getByLabel('Memory in chats');
  await pause.uncheck();
  await expect(page.getByText('Memory is paused.')).toBeVisible();
  await pause.check();
  await page.getByRole('button', { name: /Rebuild memory index/ }).click();
  await expect(page.getByText('Memory index rebuilt.')).toBeVisible();

  // Settings memory card passes an axe scan.
  const results = await new AxeBuilder({ page }).include('.settings-section').analyze();
  expect(results.violations.filter(violation => ['critical', 'serious'].includes(violation.impact ?? ''))).toEqual([]);

  await request.delete(`/api/v1/conversations/${globalConversation}`, { headers: { Origin: origin } });
  await request.delete(`/api/v1/connections/${connection.id}`, { headers: { Origin: origin } });
});

test('memory settings survive a mobile viewport and expose project policy', async ({ page, request }) => {
  const folder = await (await request.post('/api/v1/folders', {
    headers,
    data: { name: `Mobile project ${Date.now()}` }
  })).json() as { id: string; name: string };
  await page.setViewportSize({ width: 390, height: 844 });
  await gotoSettings(page, 'memory');
  await expect(page.getByRole('heading', { name: 'Memory', exact: true, level: 2 })).toBeVisible();
  const row = page.locator('.memory-project-item').filter({ hasText: folder.name });
  await expect(row).toBeVisible();
  await expect(row.getByLabel(`Memory mode for ${folder.name}`)).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)).toBe(false);
  await page.screenshot({ path: resolve(memoryEvidence, 'memory-settings-mobile.png'), fullPage: true });
});

test('incognito turns memory off without changing anything else', async ({ page, request }) => {
  test.setTimeout(120_000);
  const connection = await createConnection(request, `Memory off browser ${Date.now()}`);
  const folder = await (await request.post('/api/v1/folders', {
    headers,
    data: { name: `Memory off project ${Date.now()}` }
  })).json() as { id: string; name: string };
  await request.post('/api/v1/memories', {
    headers,
    data: {
      scope: 'project',
      folder_id: folder.id,
      kind: 'fact',
      title: 'Memory off project fact',
      content: 'The memory-off project uses PostgreSQL for durable evidence.'
    }
  });
  const conversation = await (await request.post('/api/v1/conversations', { headers, data: {} })).json() as { id: string };
  await request.put(`/api/v1/conversations/${conversation.id}/folder`, { headers, data: { folder_id: folder.id } });

  await page.goto(`/#/chat/${conversation.id}`);
  await chooseModel(page, connection.name, 'fixture-model');
  const incognito = page.getByRole('button', { name: 'Incognito', exact: true });
  await expect(incognito).toHaveAttribute('aria-pressed', 'false');
  await incognito.click();
  await expect(incognito).toHaveAttribute('aria-pressed', 'true');

  // Every ordinary tool and control stays available; only memory changes.
  await expect(page.getByRole('button', { name: 'Tools and attachments' })).toBeVisible();
  await expect(page.locator('#message-draft')).toBeEnabled();

  await send(page, 'durable evidence PostgreSQL');
  await expect(page.locator('.memory-disclosure')).toHaveCount(0);

  const stored = await (await request.get(`/api/v1/conversations/${conversation.id}`)).json() as { conversation: { memory_enabled: boolean } };
  expect(stored.conversation.memory_enabled).toBe(false);

  // The chat is still an ordinary saved chat: reload, its project row, and search keep it.
  await page.reload();
  await expect(page.getByRole('button', { name: 'Incognito', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await expect(page.locator('.message-list')).toContainText('streamed fixture');
  await page.locator(`[data-project-id="${folder.id}"]`).getByRole('button', { name: folder.name, exact: true }).click();
  await expect(page.locator(`#sidebar-project-${folder.id}`)).toContainText('PostgreSQL');
  const found = await (await request.get('/api/v1/search?q=durable%20evidence&limit=20&offset=0')).json() as unknown[];
  expect(found.length).toBeGreaterThan(0);

  await page.getByRole('button', { name: 'Incognito', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Incognito', exact: true })).toHaveAttribute('aria-pressed', 'false');
  await send(page, 'durable evidence PostgreSQL');
  await expect(page.locator('.memory-disclosure')).toContainText('Memory off project fact');
  await page.screenshot({ path: resolve(privacyEvidence, 'incognito-memory-off-desktop.png'), fullPage: true });

  await request.delete(`/api/v1/conversations/${conversation.id}`, { headers: { Origin: origin } });
  await request.delete(`/api/v1/connections/${connection.id}`, { headers: { Origin: origin } });
});
