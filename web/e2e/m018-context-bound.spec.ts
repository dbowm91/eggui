import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { mockProviderUrl } from './test-config';
import { gotoSettings } from './settings-nav';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/bots/m018/screenshots');

test.describe.configure({ timeout: 180_000 });

type ConversationContext = {
  max_message_bytes: number;
  live_messages: number;
  archived_messages: number;
  summary_version: number | null;
};
type ConversationRecord = { id: string; selected_branch_id: string };
type BotRecord = {
  id: string;
  name: string;
  conversation_id: string;
  folder_id: string;
  memory_work_calls_today?: number;
};

// Match the bot browser gates: each test starts from an empty owner workspace.
test.beforeEach(async ({ request }) => {
  const bots = await (await request.get('/api/v1/bots')).json() as BotRecord[];
  for (const bot of bots) {
    await request.delete('/api/v1/bots/' + bot.id, { headers: { Origin: origin } });
  }
  const notifications = await (await request.get('/api/v1/notifications?limit=200&offset=0')).json() as Array<{ id: string }>;
  for (const notification of notifications) {
    await request.delete('/api/v1/notifications/' + notification.id, { headers: { Origin: origin } });
  }
  const conversations = await (await request.get('/api/v1/conversations?include_archived=true&limit=200&offset=0')).json() as Array<{ id: string }>;
  for (const conversation of conversations) {
    await request.delete('/api/v1/conversations/' + conversation.id, { headers: { Origin: origin } });
  }
});

async function createConversation(request: APIRequestContext): Promise<ConversationRecord> {
  const response = await request.post('/api/v1/conversations', { headers, data: {} });
  expect(response.status()).toBe(201);
  return await response.json() as ConversationRecord;
}

async function createConnection(request: APIRequestContext): Promise<{ id: string; name: string }> {
  const response = await request.post('/api/v1/connections', {
    headers,
    data: { name: 'M018 mock ' + Date.now(), base_url: mockProviderUrl }
  });
  expect(response.status()).toBe(201);
  return await response.json() as { id: string; name: string };
}

async function createBot(request: APIRequestContext, name: string): Promise<BotRecord> {
  const response = await request.post('/api/v1/bots', { headers, data: { name } });
  expect(response.status()).toBe(201);
  return await response.json() as BotRecord;
}

async function chooseModel(page: Page, connectionName: string): Promise<void> {
  await page.locator('.model-picker-trigger').click();
  const picker = page.locator('.model-picker-content');
  await expect(picker).toBeVisible();
  const connections = picker.locator('.model-picker-connections button');
  await expect(connections.first()).toBeVisible();
  const connection = connections.filter({ hasText: connectionName }).first();
  await (await connection.count() ? connection : connections.first()).dispatchEvent('click');
  const model = picker.locator('.model-option').filter({ hasText: 'bot-model' }).first();
  await expect(model).toBeVisible({ timeout: 15_000 });
  await model.dispatchEvent('click');
  await expect(picker).toHaveCount(0);
}

async function contextFor(request: APIRequestContext, conversationId: string): Promise<ConversationContext> {
  const response = await request.get('/api/v1/conversations/' + conversationId + '/context');
  expect(response.ok()).toBe(true);
  return await response.json() as ConversationContext;
}

async function runThroughApi(
  request: APIRequestContext,
  conversationId: string,
  connectionId: string,
  userContent: string
): Promise<void> {
  const started = await request.post('/api/v1/conversations/' + conversationId + '/runs', {
    headers,
    data: {
      user_content: userContent,
      model_connection_id: connectionId,
      model_id: 'bot-model'
    }
  });
  expect(started.status()).toBe(202);
  const run = await started.json() as { id: string };
  await expect.poll(async () => {
    const response = await request.get('/api/v1/runs/' + run.id);
    if (!response.ok()) return 'missing';
    return ((await response.json()) as { status: string }).status;
  }, { timeout: 60_000, intervals: [250, 500, 1000] }).toBe('completed');
}

async function send(page: Page, text: string): Promise<void> {
  await page.locator('#message-draft').fill(text);
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
}

test('M018 composer refuses a multibyte draft above the server byte bound', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const connection = await createConnection(request);
  const conversation = await createConversation(request);
  await page.goto('/#/chat/' + conversation.id);
  await expect(page.locator('#message-draft')).toBeVisible();
  await chooseModel(page, connection.name);

  const context = await contextFor(request, conversation.id);
  expect(context.max_message_bytes).toBe(262_144);
  // JS character count is under the limit, but UTF-8 bytes are over it.
  const draft = 'é'.repeat(131_073);
  const draftBytes = new TextEncoder().encode(draft).byteLength;
  expect(draft.length).toBe(131_073);
  expect(draft.length).toBeLessThan(context.max_message_bytes);
  expect(draftBytes).toBe(262_146);
  expect(draftBytes).toBeGreaterThan(context.max_message_bytes);

  await page.locator('#message-draft').fill(draft);
  await expect(page.getByRole('alert')).toContainText('This message exceeds the');
  await expect(page.getByRole('alert')).toContainText('limit. Shorten it before sending.');
  const sendButton = page.getByRole('button', { name: 'Send message', exact: true });
  await expect(sendButton).toBeDisabled();
  await page.screenshot({ path: resolve(evidence, '01-composer-byte-limit.png'), fullPage: false });

  // Clearing the oversized value to a valid draft re-enables Send.
  await page.locator('#message-draft').fill('short valid draft');
  await expect(page.getByRole('alert')).toHaveCount(0);
  await expect(sendButton).toBeEnabled();
});

test('M018 server refuses an over-bound send with 413 and stores no message', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const conversation = await createConversation(request);
  await page.goto('/#/chat/' + conversation.id);
  await expect(page.locator('#message-draft')).toBeVisible();

  const before = await contextFor(request, conversation.id);
  expect(before.max_message_bytes).toBe(262_144);
  expect(before.live_messages).toBe(0);
  const overBound = 'é'.repeat(131_073);
  expect(new TextEncoder().encode(overBound).byteLength).toBeGreaterThan(before.max_message_bytes);
  const response = await request.post('/api/v1/conversations/' + conversation.id + '/runs', {
    headers,
    data: {
      user_content: overBound,
      model_connection_id: 'not-reached-because-message-is-too-large',
      model_id: 'bot-model'
    }
  });
  expect(response.status()).toBe(413);
  expect(await response.json()).toMatchObject({ code: 'message_too_large' });

  const after = await contextFor(request, conversation.id);
  expect(after.live_messages).toBe(before.live_messages);
  expect(after.archived_messages).toBe(before.archived_messages);
  const detailResponse = await request.get('/api/v1/conversations/' + conversation.id);
  expect(detailResponse.ok()).toBe(true);
  const detail = await detailResponse.json() as { messages: unknown[] };
  expect(detail.messages).toHaveLength(0);
  await page.screenshot({ path: resolve(evidence, '02-server-refusal-no-stored-message.png'), fullPage: false });
});

test('M018 compacted chat marks the archive and opens its read-only transcript', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const connection = await createConnection(request);
  const conversation = await createConversation(request);

  // Four individually admissible 236 KB turns exceed the 900 KiB assembled
  // context budget. The fourth run's real dispatch preflight archives the
  // earlier turns before dispatching its pending message.
  for (let index = 1; index <= 4; index += 1) {
    const prefix = 'M018-ARCHIVED-TURN-' + index + ' ';
    const userContent = prefix + 'x'.repeat(236_000 - prefix.length);
    expect(new TextEncoder().encode(userContent).byteLength).toBe(236_000);
    await runThroughApi(request, conversation.id, connection.id, userContent);
  }

  const compacted = await contextFor(request, conversation.id);
  expect(compacted.archived_messages).toBeGreaterThan(0);
  expect(compacted.summary_version).not.toBeNull();
  await page.goto('/#/chat/' + conversation.id);
  const liveTimeline = page.locator('.message-list-inner');
  await expect(liveTimeline.getByText(/earlier turns summarized/)).toBeVisible({ timeout: 30_000 });
  await expect(liveTimeline).not.toContainText('M018-ARCHIVED-TURN-1');
  await expect(liveTimeline).toContainText('M018-ARCHIVED-TURN-4');
  await page.screenshot({ path: resolve(evidence, '03-compacted-live-timeline.png'), fullPage: false });

  await page.getByRole('button', { name: 'View archived' }).click();
  const dialog = page.getByRole('dialog', { name: 'Archived transcript' });
  await expect(dialog).toBeVisible();
  await expect(dialog).toContainText('Earlier turns from this branch, read-only.');
  const archiveList = dialog.getByRole('list', { name: 'Archived messages' });
  await expect(archiveList).toContainText('M018-ARCHIVED-TURN-1');
  await expect(archiveList).toContainText('M018-ARCHIVED-TURN-3');
  await expect(liveTimeline).not.toContainText('M018-ARCHIVED-TURN-1');
  await page.screenshot({ path: resolve(evidence, '04-archived-transcript-dialog.png'), fullPage: false });
});

test('M019 Settings labels the recorded bot usage as background memory work', async ({ page, request }) => {
  // The extraction worker debounces eligible user turns for 90 seconds.
  test.setTimeout(240_000);
  await mkdir(evidence, { recursive: true });
  const enabled = await request.patch('/api/v1/settings', {
    headers,
    data: { memory_enabled: true, memory_auto_capture: true }
  });
  expect(enabled.status()).toBe(200);

  const connection = await createConnection(request);
  const bot = await createBot(request, 'M019 background work bot');
  const memory = await request.post('/api/v1/memories', {
    headers,
    data: {
      scope: 'project',
      folder_id: bot.folder_id,
      kind: 'fact',
      title: 'M019 extraction evidence',
      content: 'The release train leaves on Thursday.'
    }
  });
  expect(memory.status()).toBe(201);

  await page.goto('/#/chat/' + bot.conversation_id);
  await chooseModel(page, connection.name);
  await send(page, 'When does the release train leave?');
  await expect(page.locator('.message.message--assistant').last()).toContainText('Noted.', { timeout: 30_000 });

  await expect.poll(async () => {
    const response = await request.get('/api/v1/bots/' + bot.id);
    if (!response.ok()) return 0;
    return ((await response.json()) as BotRecord).memory_work_calls_today ?? 0;
  }, { timeout: 210_000, intervals: [1_000, 2_000] }).toBeGreaterThan(0);

  await gotoSettings(page, 'bots');
  const settingsRow = page.locator('.bot-settings-row[data-bot-id="' + bot.id + '"]');
  await expect(settingsRow).toBeVisible();
  const memoryWork = settingsRow.locator('.bot-budget-memory');
  await expect(memoryWork).toContainText(/^Background memory work:/);
  await expect(memoryWork).not.toContainText(/^Memory work:/);
  await settingsRow.scrollIntoViewIfNeeded();
  await page.screenshot({ path: resolve(evidence, '05-background-memory-work-label.png'), fullPage: false });
});
