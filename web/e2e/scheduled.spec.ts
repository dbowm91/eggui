import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { mockProviderUrl } from './test-config';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/scheduled-tasks/001/screenshots');

// These are multi-step browser gates: create, run, notify, edit, pause, delete.
test.describe.configure({ timeout: 120_000 });

async function userConversations(request: APIRequestContext, includeArchived = false) {
  const query = includeArchived ? '?include_archived=true&limit=100&offset=0' : '?limit=100&offset=0';
  const [conversationsResponse, botsResponse] = await Promise.all([
    request.get(`/api/v1/conversations${query}`),
    request.get('/api/v1/bots')
  ]);
  const conversations = await conversationsResponse.json() as Array<{ id: string; title: string }>;
  const bots = await botsResponse.json() as Array<{ conversation_id: string }>;
  const botConversationIds = new Set(bots.map(bot => bot.conversation_id));
  return conversations.filter(item => !botConversationIds.has(item.id));
}

test.beforeEach(async ({ request }) => {
  // Durable background work must not leak between runs: delete every task
  // (which cancels an active run) and clear notifications and chats.
  const tasks = await (await request.get('/api/v1/scheduled-tasks')).json() as Array<{ id: string }>;
  for (const task of tasks) {
    await request.delete(`/api/v1/scheduled-tasks/${task.id}`, { headers: { Origin: origin } });
  }
  const notifications = await (await request.get('/api/v1/notifications?limit=200&offset=0')).json() as Array<{ id: string }>;
  for (const notification of notifications) {
    await request.delete(`/api/v1/notifications/${notification.id}`, { headers: { Origin: origin } });
  }
  for (const conversation of await userConversations(request, true)) {
    await request.delete(`/api/v1/conversations/${conversation.id}`, { headers: { Origin: origin } });
  }
  const settings = await request.patch('/api/v1/settings', {
    headers,
    data: { scheduled_tasks_enabled: true, scheduled_task_model_creation: true, task_notifications_enabled: true, timezone: 'America/New_York' }
  });
  expect(settings.ok()).toBe(true);
});

async function createConnection(request: APIRequestContext) {
  const created = await request.post('/api/v1/connections', {
    headers,
    data: { name: `Scheduled mock ${Date.now()}-${Math.random().toString(16).slice(2, 8)}`, base_url: mockProviderUrl }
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
  return conversation.id;
}

async function send(page: Page, text: string) {
  await page.locator('#message-draft').fill(text);
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
}

async function expectTaskRow(page: Page, title: string) {
  const row = page.locator('.scheduled-row').filter({ hasText: title });
  await expect(row).toBeVisible({ timeout: 20_000 });
  return row;
}

test('a task is created from chat, runs now, notifies, edits, pauses, resumes and deletes', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  // Register the provider before load so the sidebar's picker sees it.
  const connection = await createConnection(request);
  await page.goto('/');
  await newChat(page);
  await chooseModel(page, connection.name, 'task-model');

  await send(page, 'Check https://example.com/status every hour and tell me only when a new Codex reset is announced.');
  // The fixture model streams schedule_task; it raises one toast and never a banner.
  const toast = page.locator('.toast-region .toast').filter({ hasText: 'Scheduled task · Codex reset watch' });
  await expect(toast).toBeVisible({ timeout: 30_000 });
  await expect(toast).toContainText('next run');
  await expect(page.locator('.task-banner')).toHaveCount(0);
  await page.screenshot({ path: resolve(evidence, '01-chat-task-toast-desktop.png'), fullPage: false });

  // The Scheduled page lists the model-created task.
  await page.locator('.sidebar-nav .nav-row', { hasText: 'Scheduled' }).click();
  await expect(page).toHaveURL(/#\/scheduled$/);
  let row = await expectTaskRow(page, 'Codex reset watch');
  await expect(row).toContainText('Active');
  await expect(page.locator('.scheduled-filter.is-current')).toHaveText('All');

  // Detail panel: instructions are read-only text and the chat link exists.
  await row.locator('.scheduled-row-main').click();
  await expect(page).toHaveURL(/#\/scheduled\//);
  const detail = page.locator('.scheduled-detail');
  await expect(detail).toContainText('Check https://example.com/status every hour');
  await expect(detail).toContainText('does not see this chat');
  await page.screenshot({ path: resolve(evidence, '02-task-detail-desktop.png'), fullPage: false });

  // Run now: the fixture streams notify_owner, so the bell gains an unread item.
  await detail.getByRole('button', { name: 'Run now', exact: true }).click();
  await expect(page.locator('.bell-nav-count')).toHaveText('1', { timeout: 30_000 });
  await expect(detail.locator('.run-row').first()).toContainText(/Completed|Running/, { timeout: 30_000 });
  await expect(detail.locator('.run-row').first()).toContainText(/Completed/, { timeout: 60_000 });
  await expect(detail.locator('.run-row').first()).toContainText('Notified the owner about the new reset.');

  // The bell opens the notification and click-through opens the task chat.
  await page.locator('.sidebar-nav .bell-nav').click();
  const popover = page.locator('.bell-popover');
  await expect(popover).toBeVisible();
  await expect(popover).toContainText('New Codex reset announced');
  await expect(popover.locator('.bell-item-task').first()).toContainText('Codex reset watch');
  const sourceLink = popover.locator('a[href="https://example.com/status"]');
  await expect(sourceLink).toHaveAttribute('rel', 'noopener noreferrer');
  await page.screenshot({ path: resolve(evidence, '03-notification-bell-desktop.png'), fullPage: false });
  await popover.getByRole('button', { name: /New Codex reset announced/ }).click();
  await expect(page).toHaveURL(/#\/chat\//);
  await expect(page.locator('.task-banner')).toHaveCount(0);

  // Edit every major field through the editor.
  await page.goto('/#/scheduled');
  row = await expectTaskRow(page, 'Codex reset watch');
  await row.getByRole('button', { name: /Task actions for/ }).click();
  await page.locator('.scheduled-menu').getByRole('menuitem', { name: 'Edit' }).click();
  const editor = page.locator('.task-editor');
  await expect(editor).toBeVisible();
  await expect(page.locator('#task-editor-title')).toHaveText('Edit scheduled task');
  await editor.getByLabel('Task name').fill('Renamed reset watch');
  // Switch the recurrence so both the kind and the time are edited.
  await editor.getByLabel('Repeat').selectOption('daily');
  await editor.getByLabel('Time', { exact: true }).fill('05:00');
  await editor.getByLabel('Timezone').selectOption('Europe/Berlin');
  await editor.getByRole('button', { name: 'Save task' }).click();
  await expect(editor).toHaveCount(0);
  row = await expectTaskRow(page, 'Renamed reset watch');
  await expect(row).toContainText('Europe/Berlin');
  await expect(row).toContainText('Every day at 05:00');

  // Pause and resume.
  await row.getByRole('button', { name: /Task actions for/ }).click();
  await page.locator('.scheduled-menu').getByRole('menuitem', { name: 'Pause' }).click();
  row = await expectTaskRow(page, 'Renamed reset watch');
  await expect(row).toContainText('Paused');
  await row.getByRole('button', { name: /Task actions for/ }).click();
  await page.locator('.scheduled-menu').getByRole('menuitem', { name: 'Resume' }).click();
  row = await expectTaskRow(page, 'Renamed reset watch');
  await expect(row).toContainText('Active');

  // Reload: nothing is lost.
  await page.reload();
  row = await expectTaskRow(page, 'Renamed reset watch');
  await expect(row).toContainText('Active');

  // Delete: the task goes away, the chat stays.
  await row.getByRole('button', { name: /Task actions for/ }).click();
  await page.locator('.scheduled-menu').getByRole('menuitem', { name: 'Delete' }).click();
  const confirm = page.locator('.dialog-content');
  await expect(confirm).toContainText('An active run will be cancelled.');
  await confirm.getByRole('button', { name: 'Delete task' }).click();
  await expect(page.locator('.scheduled-list')).toHaveCount(0);
  const conversations = await userConversations(request);
  expect(conversations).toHaveLength(1);
  // The chat is kept. Its title came from the owner's first message, not the
  // task, so renaming the task did not overwrite it.
  expect(conversations[0].title.startsWith('Check https://example.com/status')).toBe(true);
});

test('filter pills keep their height at both shell sizes and long lists scroll inside the page', async ({ page, request }) => {
  const connection = await createConnection(request);
  const createTask = async (index: number) => {
    const created = await request.post('/api/v1/scheduled-tasks', {
      headers,
      data: {
        title: `Layout task ${index}`,
        instructions: 'Keep the scheduled list scrollable.',
        schedule_kind: 'once',
        once_at_ms: Date.now() + 3_600_000,
        timezone: 'UTC',
        model_connection_id: connection.id,
        model_id: 'task-model'
      }
    });
    const body = await created.text();
    expect(created.status(), body).toBe(201);
    return (JSON.parse(body) as { id: string }).id;
  };

  const createdIds: string[] = [];
  for (let index = 1; index <= 10; index += 1) {
    createdIds.push(await createTask(index));
  }

  await page.setViewportSize({ width: 1024, height: 768 });
  await page.goto('/#/scheduled');
  await expect(page.locator('.scheduled-row')).toHaveCount(10);
  const pills = page.locator('.scheduled-filter');
  const shortHeights = await pills.evaluateAll(items => items.map(item => item.getBoundingClientRect().height));
  expect(shortHeights).toHaveLength(5);
  expect(Math.max(...shortHeights) - Math.min(...shortHeights)).toBeLessThanOrEqual(1);
  const scheduledPage = page.locator('.scheduled-page');
  expect(await scheduledPage.evaluate(element => element.scrollHeight > element.clientHeight)).toBe(true);

  // Ten active tasks reach the cap and still leave spare height in the tall
  // shell, so a stretched filter row would show in the height comparison.
  await page.setViewportSize({ width: 1440, height: 1200 });
  const tallHeights = await pills.evaluateAll(items => items.map(item => item.getBoundingClientRect().height));
  expect(tallHeights).toHaveLength(5);
  expect(Math.max(...tallHeights) - Math.min(...tallHeights)).toBeLessThanOrEqual(1);
  expect(Math.abs(tallHeights[0] - shortHeights[0])).toBeLessThanOrEqual(2);

  // The cap counts only active tasks: pausing five rows frees their slots, and
  // the refilled list is taller than the shell and must scroll inside the page.
  for (const id of createdIds.slice(0, 5)) {
    const paused = await request.patch(`/api/v1/scheduled-tasks/${id}`, {
      headers,
      data: { state: 'paused' }
    });
    expect(paused.status(), await paused.text()).toBe(200);
  }
  for (let index = 11; index <= 15; index += 1) {
    await createTask(index);
  }
  await page.reload();
  await expect(page.locator('.scheduled-row')).toHaveCount(15);
  expect(await scheduledPage.evaluate(element => element.scrollHeight > element.clientHeight)).toBe(true);
  await scheduledPage.evaluate(element => { element.scrollTop = element.scrollHeight; });
  expect(await scheduledPage.evaluate(element => element.scrollTop)).toBeGreaterThan(0);
});

test('manual creation validates the form, stops a run, and the mobile drawer reaches Scheduled', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  await page.goto('/');
  const connection = await createConnection(request);
  await page.goto('/#/scheduled');
  await page.reload();
  await page.getByRole('button', { name: 'New task', exact: true }).click();
  const editor = page.locator('.task-editor');
  await expect(editor).toBeVisible();
  // A failed save keeps the form and shows the server/client error.
  await editor.getByRole('button', { name: 'Create task' }).click();
  await expect(editor.locator('.field-error').first()).toBeVisible();
  await expect(editor).toBeVisible();
  await editor.getByLabel('Task name').fill('Morning review');
  await editor.getByLabel('Instructions').fill('Summarize the local release notes and report only changes since the previous run.');
  await editor.getByRole('checkbox', { name: /Allow web search/ }).uncheck();
  await editor.getByLabel('Connection').selectOption(connection.id);
  const modelOption = editor.getByLabel('Model');
  // An exact match: the model list also carries `mcp-slow-model`.
  await expect(modelOption.locator('option', { hasText: /^slow-model$/ })).toHaveCount(1, { timeout: 15_000 });
  await modelOption.selectOption('slow-model');
  await editor.getByRole('button', { name: 'Create task' }).click();
  await expect(editor).toHaveCount(0);
  const row = await expectTaskRow(page, 'Morning review');
  await expect(row).toContainText('Active');

  // Run now starts a slow fixture run; Stop current run cancels it.
  await row.locator('.scheduled-row-main').click();
  const detail = page.locator('.scheduled-detail');
  await expect(detail).toBeVisible();
  await detail.getByRole('button', { name: 'Run now', exact: true }).click();
  await expect(detail.locator('.run-row').first()).toContainText('Running', { timeout: 20_000 });
  await row.getByRole('button', { name: /Task actions for/ }).click();
  await page.locator('.scheduled-menu').getByRole('menuitem', { name: 'Stop current run' }).click();
  await expect(detail.locator('.run-row').first()).toContainText('Cancelled', { timeout: 30_000 });

  // Delete confirmation mentions the cancellation rule.
  await row.getByRole('button', { name: /Task actions for/ }).click();
  await page.locator('.scheduled-menu').getByRole('menuitem', { name: 'Delete' }).click();
  const confirm = page.locator('.dialog-content');
  await expect(confirm).toContainText('cancelled');
  await confirm.getByRole('button', { name: 'Delete task' }).click();
  await expect(page.locator('.scheduled-list')).toHaveCount(0);

  // A server-side rejection keeps every form value and shows the server error.
  const doomed = await createConnection(request);
  await page.reload();
  await page.getByRole('button', { name: 'New task', exact: true }).click();
  const retryEditor = page.locator('.task-editor');
  await expect(retryEditor).toBeVisible();
  await retryEditor.getByLabel('Task name').fill('Doomed task');
  await retryEditor.getByLabel('Instructions').fill('This save must fail because its connection disappears.');
  await retryEditor.getByLabel('Connection').selectOption(doomed.id);
  await expect(retryEditor.getByLabel('Model').locator('option', { hasText: 'fixture-model' })).toHaveCount(1, { timeout: 15_000 });
  await retryEditor.getByLabel('Model').selectOption('fixture-model');
  const removed = await request.delete(`/api/v1/connections/${doomed.id}`, { headers: { Origin: origin } });
  expect(removed.ok()).toBe(true);
  await retryEditor.getByRole('button', { name: 'Create task' }).click();
  await expect(retryEditor.locator('.task-editor-error')).toContainText('provider connection was not found', { timeout: 15_000 });
  await expect(retryEditor).toBeVisible();
  await expect(retryEditor.getByLabel('Task name')).toHaveValue('Doomed task');
  await expect(retryEditor.getByLabel('Instructions')).toHaveValue('This save must fail because its connection disappears.');
  await retryEditor.getByRole('button', { name: 'Cancel' }).click();
  await expect(retryEditor).toHaveCount(0);
  await expect(page.locator('.scheduled-list')).toHaveCount(0);

  // Desktop capture of the empty state and the mobile drawer row.
  await page.screenshot({ path: resolve(evidence, '04-scheduled-empty-desktop.png'), fullPage: false });
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/#/scheduled');
  await page.getByRole('button', { name: 'Open navigation' }).click();
  const drawer = page.getByRole('dialog', { name: 'Workspace navigation' });
  const scheduledRow = drawer.getByRole('button', { name: /Scheduled/ });
  await expect(scheduledRow).toBeVisible();
  await expect(scheduledRow).toContainText('Scheduled');
  await page.screenshot({ path: resolve(evidence, '05-scheduled-mobile-drawer.png'), fullPage: false });
});
