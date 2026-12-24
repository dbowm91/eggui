import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { mockProviderUrl } from './test-config';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const mockRoot = mockProviderUrl.replace(/\/v1$/, '');
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/chat/008/screenshots');

type Folder = { id: string; name: string };

async function userConversations(request: APIRequestContext, includeArchived = false) {
  const query = includeArchived ? '?include_archived=true&limit=100&offset=0' : '?limit=100&offset=0';
  const [conversationsResponse, botsResponse] = await Promise.all([
    request.get(`/api/v1/conversations${query}`),
    request.get('/api/v1/bots')
  ]);
  const conversations = await conversationsResponse.json() as Array<{ id: string }>;
  const bots = await botsResponse.json() as Array<{ conversation_id: string }>;
  const botConversationIds = new Set(bots.map(bot => bot.conversation_id));
  return conversations.filter(item => !botConversationIds.has(item.id));
}

async function clearWorkspace(request: APIRequestContext) {
  for (const item of await userConversations(request, true)) {
    await request.delete(`/api/v1/conversations/${item.id}`, { headers: { Origin: origin } });
  }
  const folders = await (await request.get('/api/v1/folders')).json() as Array<{ id: string }>;
  for (const folder of folders) {
    const deleted = await request.delete(`/api/v1/folders/${folder.id}`, { headers: { Origin: origin } });
    expect(deleted.status()).toBe(204);
  }
}

async function createProject(request: APIRequestContext, name: string): Promise<Folder> {
  const created = await request.post('/api/v1/folders', { headers, data: { name } });
  expect(created.status()).toBe(201);
  return await created.json() as Folder;
}

async function createChat(request: APIRequestContext, folderId: string | undefined, title: string) {
  const created = await request.post('/api/v1/conversations', {
    headers,
    data: folderId ? { folder_id: folderId } : {}
  });
  expect(created.status()).toBe(201);
  const summary = await created.json() as { id: string };
  const patched = await request.patch(`/api/v1/conversations/${summary.id}`, { headers, data: { title } });
  expect(patched.ok()).toBe(true);
  // Keep updated_at_ms distinct so recency ordering is deterministic.
  await new Promise(done => setTimeout(done, 3));
  return { id: summary.id, title };
}

async function createConnection(request: APIRequestContext, name: string) {
  const created = await request.post('/api/v1/connections', {
    headers,
    data: { name, base_url: `${mockRoot}/v1` }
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

function projectRow(page: Page, name: string) {
  return page.locator('.project-row').filter({ hasText: name });
}

test('New chat does not add a chat until the first message is sent', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  await clearWorkspace(request);
  const connection = await createConnection(request, `Draft guard ${Date.now()}`);

  await page.setViewportSize({ width: 1280, height: 900 });
  await page.goto('/');
  await expect(page.getByRole('region', { name: 'Chat workspace' })).toBeVisible();

  for (let index = 0; index < 5; index += 1) {
    await page.locator('.sidebar-primary').getByRole('button', { name: 'New chat', exact: true }).click();
  }
  await expect(page).toHaveURL(/#\/chat$/);
  await expect(page.locator('#sidebar-recents-list .conversation-row')).toHaveCount(0);
  expect(await userConversations(request)).toEqual([]);
  await page.screenshot({ path: resolve(evidence, 'new-chat-not-persisted.png'), fullPage: true });

  await chooseModel(page, connection.name, 'fixture-model');
  await page.locator('#message-draft').fill('first real message');
  await page.locator('#message-draft').press('Enter');
  await expect(page.getByText('Response complete.')).toBeVisible({ timeout: 20_000 });

  await expect(page).toHaveURL(/#\/chat\/.+/);
  await expect(page.locator('#sidebar-recents-list .conversation-row')).toHaveCount(1);
  expect(await userConversations(request)).toHaveLength(1);
});

test('chat header drops the subtitle and switches branches from mobile conversation actions', async ({ page, request }) => {
  await clearWorkspace(request);
  const connection = await createConnection(request, `Header branches ${Date.now()}`);
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto('/');
  await page.locator('.sidebar-primary').getByRole('button', { name: 'New chat', exact: true }).click();
  await chooseModel(page, connection.name, 'fixture-model');
  const original = 'original branch stays readable';
  await page.locator('#message-draft').fill(original);
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect(page.getByText('Response complete.')).toBeVisible({ timeout: 20_000 });

  const userMessage = page.locator('.message--user').first();
  await userMessage.hover();
  await userMessage.getByRole('button', { name: 'Edit message' }).click();
  const edited = 'edited branch is independently selectable';
  await page.locator('#message-draft').fill(edited);
  await page.getByRole('button', { name: 'Save edit and generate' }).click();
  await expect(page.getByText('Response complete.')).toBeVisible({ timeout: 20_000 });
  await expect(page.locator('.chat-subtitle')).toHaveCount(0);
  await expect(page.locator('.chat-header')).not.toContainText('fixture-model');

  await page.setViewportSize({ width: 390, height: 844 });
  const actions = page.getByRole('button', { name: 'Conversation actions' });
  await actions.click();
  let branches = page.getByRole('menuitemradio');
  await expect(branches).toHaveCount(2);
  expect(await branches.evaluateAll(items => items.filter(item => item.getAttribute('aria-checked') === 'true').length)).toBe(1);
  await page.getByRole('menuitemradio', { name: 'Main' }).click();
  await expect(page.locator('.message-list')).toContainText(original);
  await expect(page.locator('.message-list')).not.toContainText(edited);

  await actions.click();
  branches = page.getByRole('menuitemradio');
  await expect(branches).toHaveCount(2);
  expect(await page.getByRole('menuitemradio', { name: 'Main' }).getAttribute('aria-checked')).toBe('true');
  await page.getByRole('menuitemradio', { name: 'Edit 1' }).click();
  await expect(page.locator('.message-list')).toContainText(edited);
  await expect(page.locator('.message-list')).not.toContainText(original);
});

test('recents list only unfiled chats and one line per chat', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  await clearWorkspace(request);
  const project = await createProject(request, 'Quiet project');
  await createChat(request, project.id, 'Filed chat');
  await createChat(request, undefined, 'Unfiled chat');

  await page.setViewportSize({ width: 1280, height: 900 });
  await page.goto('/');

  const rows = page.locator('#sidebar-recents-list .conversation-row');
  await expect(rows).toHaveCount(1);
  await expect(page.locator('#sidebar-recents-list')).toContainText('Unfiled chat');
  await expect(page.locator('#sidebar-recents-list')).not.toContainText('Filed chat');

  // Nothing inside a row names its project or repeats the section.
  await expect(page.locator('#sidebar-recents-list .conversation-meta')).toHaveCount(0);
  await expect(page.locator('#sidebar-recents-list .conversation-project')).toHaveCount(0);
  await expect(page.locator('#sidebar-recents-list .conversation-link')).toHaveCount(1);
  for (const link of await page.locator('#sidebar-recents-list .conversation-link').all()) {
    expect(await link.locator(':scope > span').count()).toBe(1);
  }
  const height = (await rows.first().boundingBox())!.height;
  expect(height).toBeLessThan(44);
  await page.screenshot({ path: resolve(evidence, 'recents-one-line.png'), fullPage: true });

  // A project chat is reachable only through its project row.
  await projectRow(page, 'Quiet project').getByRole('button', { name: 'Quiet project', exact: true }).click();
  await expect(rows).toHaveCount(1);
  await expect(page.locator(`#sidebar-project-${project.id}`)).toContainText('Filed chat');
});

test('a project expands to its last five chats with more and less', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  await clearWorkspace(request);
  const project = await createProject(request, 'Expanded project');
  for (let index = 1; index <= 7; index += 1) {
    await createChat(request, project.id, `Project chat ${String(index).padStart(2, '0')}`);
  }

  await page.setViewportSize({ width: 1280, height: 900 });
  await page.goto('/');
  const nameButton = projectRow(page, 'Expanded project').getByRole('button', { name: 'Expanded project', exact: true });
  const expanded = page.locator(`#sidebar-project-${project.id}`);

  await expect(nameButton).toHaveAttribute('aria-expanded', 'false');
  await nameButton.click();
  await expect(nameButton).toHaveAttribute('aria-expanded', 'true');
  // A project's inline chats reuse the shared conversation row, so they carry
  // `.conversation-row` and not a project-specific class.
  await expect(expanded.locator('.conversation-row')).toHaveCount(5);
  await expect(expanded.locator('.conversation-row').first()).toContainText('Project chat 07');
  const more = expanded.getByRole('button', { name: 'More' });
  await expect(more).toBeVisible();
  await expect(expanded.getByRole('button', { name: 'Less' })).toHaveCount(0);
  await page.screenshot({ path: resolve(evidence, 'project-expanded-five.png'), fullPage: true });

  await more.click();
  await expect(expanded.locator('.conversation-row')).toHaveCount(7);
  await expect(expanded.getByRole('button', { name: 'More' })).toHaveCount(0);
  await page.screenshot({ path: resolve(evidence, 'project-expanded-more.png'), fullPage: true });
  await expanded.getByRole('button', { name: 'Less' }).click();
  await expect(expanded.locator('.conversation-row')).toHaveCount(5);

  await nameButton.click();
  await expect(expanded).toHaveCount(0);
});

test('Project home lazily lists every chat and starts a new one from its composer', async ({ page, request }) => {
  test.setTimeout(120_000);
  await mkdir(evidence, { recursive: true });
  await clearWorkspace(request);
  const project = await createProject(request, 'Home project');
  const connection = await createConnection(request, `Project home ${Date.now()}`);
  for (let index = 1; index <= 30; index += 1) {
    await createChat(request, project.id, `Home chat ${String(index).padStart(2, '0')}`);
  }
  await createChat(request, undefined, 'Outside chat');

  await page.setViewportSize({ width: 1280, height: 900 });
  await page.goto('/');
  await projectRow(page, 'Home project').getByRole('button', { name: 'Project actions for Home project' }).click();
  await page.getByRole('menuitem', { name: 'Project home' }).click();

  await expect(page).toHaveURL(new RegExp(`#/project/${project.id}$`));
  await expect(page.getByRole('heading', { name: 'Home project' })).toBeVisible();
  const rows = page.locator('.project-home-row');
  await expect(rows).toHaveCount(25);
  await expect(rows.first()).toContainText('Home chat 30');
  await expect(page.locator('.project-home-list')).not.toContainText('Outside chat');
  await page.screenshot({ path: resolve(evidence, 'project-home.png'), fullPage: true });

  // A mouse click would scroll the button into view, bringing the list's
  // 240px sentinel into range and auto-loading the next page before the click
  // lands. Activate the button through the keyboard without scrolling so the
  // button's own path remains observable.
  const loadMore = page.getByRole('button', { name: 'Load more' });
  await loadMore.evaluate((button: HTMLElement) => button.focus({ preventScroll: true }));
  await page.keyboard.press('Enter');
  await expect(rows).toHaveCount(30);
  await expect(page.getByRole('button', { name: 'Load more' })).toHaveCount(0);
  await expect(rows.last()).toContainText('Home chat 01');

  await chooseModel(page, connection.name, 'fixture-model');
  await page.locator('#project-home-draft').fill('started from the project home');
  await page.getByRole('button', { name: 'Start chat' }).click();
  await expect(page).toHaveURL(/#\/chat\/.+/);
  const createdId = new URL(page.url()).hash.split('/').pop();
  const detail = await (await request.get(`/api/v1/conversations/${createdId}`)).json() as { conversation: { folder_id: string } };
  expect(detail.conversation.folder_id).toBe(project.id);
  await expect(page.locator('.message-list')).toContainText('started from the project home');
  await page.screenshot({ path: resolve(evidence, 'project-home-composer.png'), fullPage: true });
});

test.describe('390px project home', () => {
  test.use({ viewport: { width: 390, height: 844 } });

  test('the project page fits the viewport', async ({ page, request }) => {
    await mkdir(evidence, { recursive: true });
    await clearWorkspace(request);
    const project = await createProject(request, 'Mobile home');
    for (let index = 1; index <= 3; index += 1) {
      await createChat(request, project.id, `Mobile chat ${index}`);
    }

    await page.goto(`/#/project/${project.id}`);
    await expect(page.getByRole('heading', { name: 'Mobile home' })).toBeVisible();
    await expect(page.locator('.project-home-row')).toHaveCount(3);
    await expect(page.locator('#project-home-draft')).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)).toBe(false);
    await page.screenshot({ path: resolve(evidence, 'project-home-390.png'), fullPage: true });
  });
});

test('a missing project home explains itself', async ({ page, request }) => {
  await clearWorkspace(request);
  await page.goto('/#/project/missing-project');
  await expect(page.getByText('This project no longer exists.')).toBeVisible();
  await page.getByRole('button', { name: 'Back to chat' }).click();
  await expect(page).toHaveURL(/#\/chat$/);
});
