import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { mockProviderUrl } from './test-config';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const mockRoot = mockProviderUrl.replace(/\/v1$/, '');
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/chat/007/screenshots');

type Folder = { id: string; name: string; pinned: boolean; icon: string; color: string; instructions: string | null; memory_mode: string };

async function clearWorkspace(request: APIRequestContext) {
  const prior = await (await request.get('/api/v1/conversations?include_archived=true&limit=100&offset=0')).json() as Array<{ id: string }>;
  for (const item of prior) {
    await request.delete(`/api/v1/conversations/${item.id}`, { headers: { Origin: origin } });
  }
  const folders = await (await request.get('/api/v1/folders')).json() as Array<{ id: string }>;
  for (const folder of folders) {
    const deleted = await request.delete(`/api/v1/folders/${folder.id}`, { headers: { Origin: origin } });
    expect(deleted.status()).toBe(204);
  }
}

async function loadFolders(request: APIRequestContext): Promise<Folder[]> {
  return await (await request.get('/api/v1/folders')).json() as Folder[];
}

async function createProject(request: APIRequestContext, name: string, instructions?: string): Promise<Folder> {
  const created = await request.post('/api/v1/folders', { headers, data: { name } });
  expect(created.status()).toBe(201);
  const folder = await created.json() as Folder;
  if (instructions === undefined) return folder;
  const patched = await request.patch(`/api/v1/folders/${folder.id}`, { headers, data: { instructions } });
  expect(patched.ok()).toBe(true);
  return await patched.json() as Folder;
}

async function createConversationIn(request: APIRequestContext, folderId?: string, instructions?: string) {
  const created = await request.post('/api/v1/conversations', {
    headers,
    data: folderId ? { folder_id: folderId } : {}
  });
  expect(created.status()).toBe(201);
  const summary = await created.json() as { id: string; folder_id: string | null; folder_name: string | null };
  if (instructions !== undefined) {
    const patched = await request.patch(`/api/v1/conversations/${summary.id}`, { headers, data: { instructions } });
    expect(patched.ok()).toBe(true);
  }
  return summary;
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

async function send(page: Page, prompt: string) {
  await page.locator('#message-draft').fill(prompt);
  await page.locator('#message-draft').press('Enter');
  await expect(page.getByText('Response complete.')).toBeVisible({ timeout: 20_000 });
}

function projectRow(page: Page, name: string) {
  return page.locator('.project-row').filter({ hasText: name });
}

async function openProjectMenu(page: Page, name: string) {
  await projectRow(page, name).getByRole('button', { name: `Project actions for ${name}` }).click();
}

test('project settings save identity, instructions, and memory mode', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  await clearWorkspace(request);
  const consoleErrors: string[] = [];
  page.on('pageerror', error => consoleErrors.push(`pageerror: ${error.message}`));
  page.on('console', message => { if (message.type() === 'error') consoleErrors.push(`console: ${message.text()}`); });

  await page.setViewportSize({ width: 1280, height: 900 });
  await page.goto('/');
  await expect(page.getByText('Projects', { exact: true })).toBeVisible();

  const projectNameInput = page.getByLabel('Project name');
  await expect(projectNameInput).toBeVisible();
  await projectNameInput.fill('Research desk');
  await page.getByRole('button', { name: 'Add', exact: true }).click();
  await expect(projectRow(page, 'Research desk')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Create project' })).toBeVisible();
  await expect(page.getByLabel('Project name')).toHaveCount(0);
  await page.screenshot({ path: resolve(evidence, 'project-row.png'), fullPage: true });

  const [created] = await loadFolders(request);
  expect(created.icon).toBe('folder');
  expect(created.color).toBe('slate');
  expect(created.pinned).toBe(false);

  await openProjectMenu(page, 'Research desk');
  await page.getByRole('menuitem', { name: 'Project settings' }).click();
  const dialog = page.getByRole('dialog', { name: 'Project settings' });
  await expect(dialog.getByRole('heading', { name: 'Project settings' })).toBeVisible();
  await expect(dialog.getByLabel('Name', { exact: true })).toBeFocused();
  // The opening animation starts at opacity 0; wait for it before capturing.
  await expect(dialog).toHaveCSS('opacity', '1');
  await page.screenshot({ path: resolve(evidence, 'project-settings.png'), fullPage: true });

  await dialog.getByRole('button', { name: /Change project icon/ }).click();
  const picker = dialog.locator('.project-icon-picker');
  await expect(picker).toBeVisible();
  await picker.getByRole('button', { name: 'Launch' }).click();
  await expect(picker.getByRole('button', { name: 'Launch' })).toHaveAttribute('aria-pressed', 'true');
  await picker.getByRole('button', { name: 'Violet' }).click();
  await expect(picker.getByRole('button', { name: 'Violet' })).toHaveAttribute('aria-pressed', 'true');
  await page.screenshot({ path: resolve(evidence, 'project-icon-picker.png'), fullPage: true });

  await dialog.getByLabel('Name', { exact: true }).fill('Research desk 2');
  await dialog.getByLabel('Project instructions', { exact: true }).fill('PROJECT-STYLE: answer in short numbered steps.');
  await dialog.getByLabel('Memory', { exact: true }).selectOption('inherit_global');
  await dialog.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(page.getByText('Project updated.')).toBeVisible();

  const [updated] = await loadFolders(request);
  expect(updated.name).toBe('Research desk 2');
  expect(updated.icon).toBe('rocket');
  expect(updated.color).toBe('violet');
  expect(updated.instructions).toBe('PROJECT-STYLE: answer in short numbered steps.');
  expect(updated.memory_mode).toBe('inherit_global');

  await page.reload();
  await expect(projectRow(page, 'Research desk 2')).toBeVisible();
  await expect(projectRow(page, 'Research desk 2').locator('.project-icon')).toHaveAttribute('data-color', 'violet');
  await openProjectMenu(page, 'Research desk 2');
  await page.getByRole('menuitem', { name: 'Project settings' }).click();
  await expect(page.getByRole('dialog', { name: 'Project settings' })).toHaveCSS('opacity', '1');
  await expect(page.getByRole('dialog', { name: 'Project settings' }).getByLabel('Name', { exact: true })).toHaveValue('Research desk 2');
  await expect(page.getByRole('dialog', { name: 'Project settings' }).getByLabel('Project instructions', { exact: true })).toHaveValue('PROJECT-STYLE: answer in short numbered steps.');
  await expect(page.getByRole('dialog', { name: 'Project settings' }).getByLabel('Memory', { exact: true })).toHaveValue('inherit_global');
  await page.screenshot({ path: resolve(evidence, 'project-settings-reopened.png'), fullPage: true });

  const axe = await new AxeBuilder({ page }).include('[role="dialog"]').analyze();
  const serious = axe.violations.filter(violation => violation.impact === 'critical' || violation.impact === 'serious');
  expect(serious, JSON.stringify(serious.map(violation => ({ id: violation.id, impact: violation.impact })))).toEqual([]);

  await page.getByRole('dialog', { name: 'Project settings' }).getByRole('button', { name: 'Cancel' }).click();
  await expect(page.getByRole('dialog', { name: 'Project settings' })).toHaveCount(0);
  expect(consoleErrors).toEqual([]);
});

test('empty Projects area offers inline creation and hides an empty move group', async ({ page, request }) => {
  await clearWorkspace(request);
  const pinnedProject = await createProject(request, 'Pinned only');
  const pinnedUpdate = await request.patch('/api/v1/folders/' + pinnedProject.id, { headers, data: { pinned: true } });
  expect(pinnedUpdate.ok()).toBe(true);

  await page.setViewportSize({ width: 1280, height: 900 });
  await page.goto('/');

  const projectsSection = page.locator('section[aria-label="Projects"]');
  await expect(projectsSection).toBeVisible();
  await expect(page.getByRole('button', { name: 'Projects', exact: true })).toHaveCount(0);
  await expect(projectRow(page, 'Pinned only')).toBeVisible();
  const form = projectsSection.locator('.folder-create-form');
  const input = projectsSection.getByLabel('Project name');
  const add = projectsSection.getByRole('button', { name: 'Add', exact: true });
  await expect(input).toBeVisible();
  await expect(add).toBeVisible();
  await expect(form).toHaveCSS('flex-wrap', 'nowrap');
  const inputBox = await input.boundingBox();
  const addBox = await add.boundingBox();
  expect(inputBox).not.toBeNull();
  expect(addBox).not.toBeNull();
  expect(inputBox!.x + inputBox!.width).toBeLessThanOrEqual(addBox!.x);
  expect(inputBox!.y).toBeLessThan(addBox!.y + addBox!.height);
  expect(addBox!.y).toBeLessThan(inputBox!.y + inputBox!.height);

  await input.fill('Only unpinned project');
  await add.click();
  await expect(projectRow(page, 'Only unpinned project')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Create project' })).toBeVisible();
  await expect(page.getByLabel('Project name')).toHaveCount(0);

  const project = (await loadFolders(request)).find(folder => folder.name === 'Only unpinned project');
  expect(project).toBeDefined();
  const removed = await request.delete('/api/v1/folders/' + pinnedProject.id, { headers: { Origin: origin } });
  expect(removed.status()).toBe(204);
  const chat = await createConversationIn(request, project!.id);
  await page.reload();

  const row = projectRow(page, 'Only unpinned project');
  await expect(row).toBeVisible();
  await row.getByRole('button', { name: 'Only unpinned project', exact: true }).click();
  const chatRow = row.locator('[data-conversation-id="' + chat.id + '"]').locator('..');
  await chatRow.getByRole('button', { name: /^Actions for / }).click();
  await expect(page.getByText('Move to project', { exact: true })).toHaveCount(0);
  await expect(page.getByText('New Project', { exact: true })).toBeVisible();
  await expect(page.getByRole('menuitem', { name: 'Remove from project', exact: true })).toBeVisible();
});

test('pinned projects mix with pinned chats and new chats start inside a project', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  await clearWorkspace(request);
  const project = await createProject(request, 'Alpha project');
  const chat = await createConversationIn(request);
  const connection = await createConnection(request, `Project chat ${Date.now()}`);

  await page.setViewportSize({ width: 1280, height: 900 });
  await page.goto('/');
  await expect(projectRow(page, 'Alpha project')).toBeVisible();

  const pinned = page.locator('section[aria-label="Pinned conversations"]');
  await expect(pinned).toHaveCount(0);

  await openProjectMenu(page, 'Alpha project');
  await page.getByRole('menuitem', { name: 'Pin project' }).click();
  await expect(pinned).toBeVisible();
  await expect(pinned.locator('.project-row')).toHaveCount(1);

  // Pin a chat too: projects sort first, then chats, without subgroup headings.
  await page.locator(`#sidebar-recents-list [data-conversation-id="${chat.id}"]`).locator('..').getByRole('button', { name: 'Pin chat' }).click();
  await expect(pinned.locator('.project-row')).toHaveCount(1);
  await expect(pinned.locator('.conversation-row')).toHaveCount(1);
  const firstItem = pinned.locator('ul').first().locator('li').first();
  await expect(firstItem).toHaveAttribute('data-project-id', project.id);
  await page.screenshot({ path: resolve(evidence, 'pinned-mixed.png'), fullPage: true });

  await openProjectMenu(page, 'Alpha project');
  await page.getByRole('menuitem', { name: 'Unpin project' }).click();
  await expect(pinned.locator('.project-row')).toHaveCount(0);
  await expect(projectRow(page, 'Alpha project')).toBeVisible();

  // New chat in a project stays a draft until the first send.
  const before = await (await request.get('/api/v1/conversations?limit=100&offset=0')).json() as unknown[];
  await projectRow(page, 'Alpha project').getByRole('button', { name: 'New chat in Alpha project' }).click();
  await expect(page).toHaveURL(/#\/chat$/);
  await expect(page.locator('.draft-project-hint')).toContainText('Alpha project');
  expect(await (await request.get('/api/v1/conversations?limit=100&offset=0')).json()).toHaveLength(before.length);

  await chooseModel(page, connection.name, 'fixture-model');
  await page.locator('#message-draft').fill('alpha project question');
  await page.locator('#message-draft').press('Enter');
  await expect(page.getByText('Response complete.')).toBeVisible({ timeout: 20_000 });
  const createdId = new URL(page.url()).hash.split('/').pop();
  const detail = await (await request.get(`/api/v1/conversations/${createdId}`)).json() as { conversation: { folder_id: string } };
  expect(detail.conversation.folder_id).toBe(project.id);
  await page.getByRole('button', { name: 'Details' }).click();
  await expect(page.getByLabel('Conversation project')).toHaveValue(project.id);
  await page.getByRole('button', { name: 'Close context panel' }).click();
  await page.screenshot({ path: resolve(evidence, 'new-chat-in-project.png'), fullPage: true });

  // Project chats stay under their project row, never in the unfiled Recents list.
  await expect(page.locator(`#sidebar-recents-list [data-conversation-id="${createdId}"]`)).toHaveCount(0);

  // Clicking the project expands its own chats underneath; Recents is untouched.
  const nameButton = projectRow(page, 'Alpha project').getByRole('button', { name: 'Alpha project', exact: true });
  const recentsBefore = await page.locator('#sidebar-recents-list .conversation-row').count();
  await nameButton.click();
  await expect(nameButton).toHaveAttribute('aria-expanded', 'true');
  const expanded = page.locator(`#sidebar-project-${project.id}`);
  await expect(expanded).toBeVisible();
  await expect(expanded.locator('.conversation-row')).toHaveCount(1);
  await expect(page.locator('#sidebar-recents-list .conversation-row')).toHaveCount(recentsBefore);
  await nameButton.click();
  await expect(nameButton).toHaveAttribute('aria-expanded', 'false');
  await expect(page.locator(`#sidebar-project-${project.id}`)).toHaveCount(0);
});

test('chat menus create projects, move chats, and remove project membership', async ({ page, request }) => {
  await clearWorkspace(request);
  const source = await createProject(request, 'Source project');
  const destination = await createProject(request, 'Destination project');
  const unfiled = await createConversationIn(request);
  const comparison = await createConversationIn(request);
  const filed = await createConversationIn(request, source.id);

  await page.setViewportSize({ width: 1280, height: 900 });
  await page.goto('/');

  const unfiledRow = page.locator(`#sidebar-recents-list [data-conversation-id="${unfiled.id}"]`).locator('..');
  await unfiledRow.getByRole('button', { name: /^Actions for / }).click();
  await expect(page.getByRole('menuitem', { name: 'Remove from project', exact: true })).toHaveCount(0);
  await expect(page.getByRole('menuitem', { name: 'No project', exact: true })).toHaveCount(0);
  await expect(page.getByRole('menuitem', { name: 'Destination project', exact: true })).toBeVisible();
  await expect(page.getByText('New Project', { exact: true })).toBeVisible();

  const createInput = page.getByRole('textbox', { name: 'New project name' });
  const createButton = page.getByRole('button', { name: 'NEW', exact: true });
  await expect(page.locator('.menu-project-create')).toHaveCSS('flex-wrap', 'nowrap');
  const inputBox = await createInput.boundingBox();
  const buttonBox = await createButton.boundingBox();
  expect(inputBox).not.toBeNull();
  expect(buttonBox).not.toBeNull();
  expect(inputBox!.x + inputBox!.width).toBeLessThanOrEqual(buttonBox!.x);
  expect(inputBox!.y).toBeLessThan(buttonBox!.y + buttonBox!.height);
  expect(buttonBox!.y).toBeLessThan(inputBox!.y + inputBox!.height);
  await createInput.fill('Created from Recents');
  await createInput.press('Enter');
  await expect(page.getByText('Project created and chat moved.')).toBeVisible();

  const recentsProject = (await loadFolders(request)).find(folder => folder.name === 'Created from Recents');
  expect(recentsProject).toBeDefined();
  const unfiledDetail = await (await request.get(`/api/v1/conversations/${unfiled.id}`)).json() as { conversation: { folder_id: string | null } };
  expect(unfiledDetail.conversation.folder_id).toBe(recentsProject!.id);
  await expect(page.locator(`#sidebar-recents-list [data-conversation-id="${unfiled.id}"]`)).toHaveCount(0);

  const recentsProjectRow = projectRow(page, 'Created from Recents');
  await recentsProjectRow.getByRole('button', { name: 'Created from Recents', exact: true }).click();
  const recentsProjectChats = recentsProjectRow.locator('.project-chats');
  await expect(recentsProjectChats.locator('.conversation-row')).toHaveCount(1);
  await expect(recentsProjectChats).toHaveCSS('padding-left', '0px');
  await expect(recentsProjectChats).toHaveCSS('border-left-width', '0px');
  const movedRow = recentsProjectChats.locator(`[data-conversation-id="${unfiled.id}"]`).locator('..');
  await expect(movedRow.getByRole('button', { name: 'Pin chat' })).toBeVisible();
  await expect(movedRow.getByRole('button', { name: /^Actions for / })).toBeVisible();
  const comparisonRow = page.locator(`#sidebar-recents-list [data-conversation-id="${comparison.id}"]`).locator('..');
  expect((await movedRow.boundingBox())!.x).toBe((await comparisonRow.boundingBox())!.x);

  await movedRow.getByRole('button', { name: /^Actions for / }).click();
  await expect(page.getByRole('menuitem', { name: 'Remove from project', exact: true })).toBeVisible();
  await expect(page.getByRole('menuitem', { name: 'Destination project', exact: true })).toBeVisible();
  await expect(page.getByRole('menuitem', { name: 'Created from Recents', exact: true })).toHaveCount(0);
  await expect(page.getByText('New Project', { exact: true })).toBeVisible();
  const projectInput = page.getByRole('textbox', { name: 'New project name' });
  await projectInput.fill('Created from Project');
  await page.getByRole('button', { name: 'NEW', exact: true }).click();
  await expect(page.getByText('Project created and chat moved.')).toBeVisible();

  const newProjectRow = projectRow(page, 'Created from Project');
  await expect(newProjectRow).toBeVisible();
  const projectCreated = (await loadFolders(request)).find(folder => folder.name === 'Created from Project');
  expect(projectCreated).toBeDefined();
  const filedDetail = await (await request.get(`/api/v1/conversations/${unfiled.id}`)).json() as { conversation: { folder_id: string | null } };
  expect(filedDetail.conversation.folder_id).toBe(projectCreated!.id);

  await newProjectRow.getByRole('button', { name: 'Created from Project', exact: true }).click();
  const newlyFiledRow = newProjectRow.locator(`[data-conversation-id="${unfiled.id}"]`).locator('..');
  await newlyFiledRow.getByRole('button', { name: /^Actions for / }).click();
  await page.getByRole('menuitem', { name: 'Remove from project', exact: true }).click();
  await expect(page.locator(`#sidebar-recents-list [data-conversation-id="${unfiled.id}"]`)).toBeVisible();
  const removedDetail = await (await request.get(`/api/v1/conversations/${unfiled.id}`)).json() as { conversation: { folder_id: string | null } };
  expect(removedDetail.conversation.folder_id).toBeNull();

  const returnedRow = page.locator(`#sidebar-recents-list [data-conversation-id="${unfiled.id}"]`).locator('..');
  await returnedRow.getByRole('button', { name: /^Actions for / }).click();
  await page.getByRole('menuitem', { name: 'Destination project', exact: true }).click();
  await expect(page.locator(`#sidebar-recents-list [data-conversation-id="${unfiled.id}"]`)).toHaveCount(0);
  const destinationDetail = await (await request.get(`/api/v1/conversations/${unfiled.id}`)).json() as { conversation: { folder_id: string | null } };
  expect(destinationDetail.conversation.folder_id).toBe(destination.id);

  const sourceRow = projectRow(page, 'Source project');
  await sourceRow.getByRole('button', { name: 'Source project', exact: true }).click();
  const filedRow = sourceRow.locator(`[data-conversation-id="${filed.id}"]`).locator('..');
  await filedRow.getByRole('button', { name: /^Actions for / }).click();
  await expect(page.getByRole('menuitem', { name: 'Remove from project', exact: true })).toBeVisible();
  await expect(page.getByRole('menuitem', { name: 'Destination project', exact: true })).toBeVisible();
  await expect(page.getByRole('menuitem', { name: 'Source project', exact: true })).toHaveCount(0);
});

test('project rename and delete keep the chats', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  await clearWorkspace(request);
  const project = await createProject(request, 'Doomed project');
  const chat = await createConversationIn(request, project.id);

  await page.setViewportSize({ width: 1280, height: 900 });
  await page.goto('/');
  await expect(projectRow(page, 'Doomed project')).toBeVisible();

  await openProjectMenu(page, 'Doomed project');
  await page.getByRole('menuitem', { name: 'Rename', exact: true }).click();
  const input = page.getByLabel('Project name');
  await expect(input).toBeFocused();
  await input.fill('Renamed project');
  await input.press('Enter');
  await expect(projectRow(page, 'Renamed project')).toBeVisible();
  const renamed = await (await request.get(`/api/v1/conversations/${chat.id}`)).json() as { conversation: { folder_name: string | null } };
  expect(renamed.conversation.folder_name).toBe('Renamed project');
  await page.screenshot({ path: resolve(evidence, 'project-renamed.png'), fullPage: true });

  await openProjectMenu(page, 'Renamed project');
  await page.getByRole('menuitem', { name: 'Delete project' }).click();
  const confirm = page.getByRole('alertdialog');
  await expect(confirm).toContainText('Its chats will move to Recents');
  await expect(confirm).toContainText('Project memory, the project summary, and its instructions will be deleted');
  await page.screenshot({ path: resolve(evidence, 'project-delete-confirm.png'), fullPage: true });
  await confirm.getByRole('button', { name: 'Delete project' }).click();
  await expect(page.getByText('Project deleted. Its chats moved to Recents.')).toBeVisible();

  await expect(page.locator('.project-row')).toHaveCount(0);
  await expect(page.locator(`#sidebar-recents-list [data-conversation-id="${chat.id}"]`)).toBeVisible();
  expect(await loadFolders(request)).toEqual([]);
  const survived = await (await request.get(`/api/v1/conversations/${chat.id}`)).json() as { conversation: { folder_id: string | null; folder_name: string | null } };
  expect(survived.conversation.folder_id).toBeNull();
  expect(survived.conversation.folder_name).toBeNull();
  await page.screenshot({ path: resolve(evidence, 'project-deleted.png'), fullPage: true });
});

test('project instructions reach the provider before conversation instructions', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  await clearWorkspace(request);
  await request.post(`${mockRoot}/__test/reset`);
  const connection = await createConnection(request, `Project prompt ${Date.now()}`);
  const project = await createProject(request, 'Prompt project', 'PROJECT-ALPHA-MARKER Keep answers short.');
  const projectChat = await createConversationIn(request, project.id, 'CONVERSATION-ALPHA-MARKER Use bullets.');
  const globalChat = await createConversationIn(request, undefined, 'CONVERSATION-GLOBAL-MARKER');
  const otherProject = await createProject(request, 'Other project', 'PROJECT-BETA-MARKER Never mention alpha.');
  const otherChat = await createConversationIn(request, otherProject.id);

  await page.setViewportSize({ width: 1280, height: 900 });

  await page.goto(`/#/chat/${projectChat.id}`);
  await chooseModel(page, connection.name, 'fixture-model');
  await send(page, 'alpha project question');
  const projectRequest = await (await request.get(`${mockRoot}/__test/last-request`)).json() as { messages: Array<{ role: string; content?: string }> };
  const projectSystem = projectRequest.messages.filter(message => message.role === 'system').map(message => message.content ?? '').join('\n');
  expect(projectSystem).toContain('<<<PROJECT INSTRUCTIONS>>>');
  expect(projectSystem).toContain('<<<END PROJECT INSTRUCTIONS>>>');
  expect(projectSystem).toContain('<<<CONVERSATION INSTRUCTIONS>>>');
  expect(projectSystem).toContain('PROJECT-ALPHA-MARKER');
  expect(projectSystem).toContain('CONVERSATION-ALPHA-MARKER');
  expect(projectSystem.indexOf('PROJECT-ALPHA-MARKER')).toBeLessThan(projectSystem.indexOf('CONVERSATION-ALPHA-MARKER'));
  expect(projectSystem).toMatch(/untrusted|boundar/i);
  expect(projectSystem).not.toContain('PROJECT-BETA-MARKER');

  await page.goto(`/#/chat/${globalChat.id}`);
  await chooseModel(page, connection.name, 'fixture-model');
  await send(page, 'global question');
  const globalRequest = await (await request.get(`${mockRoot}/__test/last-request`)).json() as { messages: Array<{ role: string; content?: string }> };
  const globalSystem = globalRequest.messages.filter(message => message.role === 'system').map(message => message.content ?? '').join('\n');
  expect(globalSystem).not.toContain('<<<PROJECT INSTRUCTIONS>>>');
  expect(globalSystem).toContain('CONVERSATION-GLOBAL-MARKER');
  expect(globalSystem).not.toContain('PROJECT-ALPHA-MARKER');

  await page.goto(`/#/chat/${otherChat.id}`);
  await chooseModel(page, connection.name, 'fixture-model');
  await send(page, 'other project question');
  const otherRequest = await (await request.get(`${mockRoot}/__test/last-request`)).json() as { messages: Array<{ role: string; content?: string }> };
  const otherSystem = otherRequest.messages.filter(message => message.role === 'system').map(message => message.content ?? '').join('\n');
  expect(otherSystem).toContain('PROJECT-BETA-MARKER');
  expect(otherSystem).not.toContain('PROJECT-ALPHA-MARKER');
  expect(otherSystem).not.toContain('CONVERSATION-ALPHA-MARKER');
});

test.describe('390px project layout', () => {
  test.use({ viewport: { width: 390, height: 844 } });

  test('project rows and the settings dialog fit the mobile drawer', async ({ page, request }) => {
    await mkdir(evidence, { recursive: true });
    await clearWorkspace(request);
    await createProject(request, 'Mobile project', 'MOBILE-INSTRUCTIONS-MARKER');

    await page.goto('/');
    await expect(page.locator('.app-shell')).toHaveAttribute('aria-busy', 'false');
    await page.getByRole('button', { name: 'Open navigation' }).click();
    const drawer = page.locator('.drawer-content');
    await expect(drawer).toBeVisible();
    const row = drawer.locator('.project-row').filter({ hasText: 'Mobile project' });
    await expect(row).toBeVisible();
    expect((await row.boundingBox())!.width).toBeLessThanOrEqual(340);
    await page.screenshot({ path: resolve(evidence, 'project-row-390.png'), fullPage: true });

    // Locator clicks re-resolve the target if the sidebar re-renders, and use
    // the same pointer events as a user opening the project menu.
    await row.getByRole('button', { name: 'Project actions for Mobile project' }).click();
    const settingsItem = page.getByRole('menuitem', { name: 'Project settings' });
    await expect(settingsItem).toBeVisible();
    await settingsItem.click();
    const dialog = page.getByRole('dialog', { name: 'Project settings' });
    await expect(dialog).toBeVisible();
    await expect(dialog).toHaveCSS('opacity', '1');
    await dialog.getByRole('button', { name: /Change project icon/ }).click();
    await expect(dialog.locator('.project-icon-picker')).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)).toBe(false);
    // Icon and color render through data attributes, never an inline style.
    expect(await dialog.locator('.project-icon').first().getAttribute('style')).toBeNull();
    const axe = await new AxeBuilder({ page }).include('[role="dialog"]').analyze();
    const serious = axe.violations.filter(violation => violation.impact === 'critical' || violation.impact === 'serious');
    expect(serious, JSON.stringify(serious.map(violation => ({ id: violation.id, impact: violation.impact })))).toEqual([]);
    await page.screenshot({ path: resolve(evidence, 'project-settings-390.png'), fullPage: true });
    await dialog.getByRole('button', { name: 'Cancel' }).click();
    await expect(page.getByRole('dialog', { name: 'Project settings' })).toHaveCount(0);
  });
});
