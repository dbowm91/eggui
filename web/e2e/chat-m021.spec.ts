import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { mockProviderUrl } from './test-config';

// Chat M021 browser gate: the owner's first message must reach the
// conversation the route names.
//
// The symptom was already known and was fixed in the harness, not in the
// product. Commit bb163f4 ("fix(e2e): wait for the client to bind the
// conversation before the first message") made eighteen specs wait for the
// chat header before they sent. The header appears when the view has caught
// up with the route, so that wait holds the send until the defect can no
// longer happen.
//
// This gate does the opposite. It holds the workspace load open so the route
// cannot be applied, and it sends into that window on purpose. The
// conversation is created by the API before the page opens, so a message that
// lands in a conversation the client made for itself cannot pass: the
// client's conversation would be a second one, and the gate counts them.

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const mockBaseUrl = mockProviderUrl;
const evidence = resolve(process.cwd(), '../plans/closure/chat/021/screenshots');

test.describe.configure({ timeout: 180_000 });

type ConversationEntry = { id: string; title: string };

type BotPayload = {
  id: string;
  name: string;
  conversation_id: string;
  model_connection_id?: string | null;
  model_id?: string | null;
};

type RunPayload = {
  id: string;
  conversation_id: string;
  status: string;
  model_connection_id: string;
  model_id: string;
};

type MessageRecord = { role: string; content_json: string; conversation_id: string };

test.beforeEach(async ({ request }) => {
  // Durable background work must not leak between runs. Bots go first: a bot
  // conversation refuses the ordinary delete.
  const bots = await (await request.get('/api/v1/bots')).json() as Array<{ id: string }>;
  for (const bot of bots) {
    await request.delete(`/api/v1/bots/${bot.id}`, { headers: { Origin: origin } });
  }
  const conversations = await (await request.get('/api/v1/conversations?include_archived=true&limit=200&offset=0')).json() as Array<{ id: string }>;
  for (const conversation of conversations) {
    await request.delete(`/api/v1/conversations/${conversation.id}`, { headers: { Origin: origin } });
  }
});

async function createConnection(request: APIRequestContext) {
  const created = await request.post('/api/v1/connections', {
    headers,
    data: { name: `M021 mock ${Date.now()}-${Math.random().toString(16).slice(2, 8)}`, base_url: mockBaseUrl }
  });
  expect(created.status()).toBe(201);
  return await created.json() as { id: string; name: string };
}

async function createConversation(request: APIRequestContext) {
  const created = await request.post('/api/v1/conversations', { headers, data: {} });
  expect(created.status()).toBe(201);
  return await created.json() as ConversationEntry;
}

async function createBot(request: APIRequestContext, name: string) {
  const created = await request.post('/api/v1/bots', { headers, data: { name } });
  expect(created.status()).toBe(201);
  return await created.json() as BotPayload;
}

async function listConversations(request: APIRequestContext) {
  return await (await request.get('/api/v1/conversations?include_archived=true&limit=200&offset=0')).json() as ConversationEntry[];
}

async function chooseModel(page: Page, connectionName: string, modelId: string) {
  await page.locator('.model-picker-trigger').click();
  await expect(page.locator('.model-picker-content')).toBeVisible();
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

/**
 * Send with no wait for the chat header. The header is the signal that the
 * view has caught up with the route, and waiting for it is the harness
 * workaround that hid this defect.
 */
async function send(page: Page, text: string) {
  await page.locator('#message-draft').fill(text);
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
}

/**
 * Hold one workspace load open. The route is applied by an effect that waits
 * for the whole workspace, so a slow load keeps the route unapplied while the
 * composer is already usable. That window is where the defect lived, and
 * the gate sends into it on purpose.
 */
async function holdTheWorkspaceOpen(page: Page) {
  await page.route(/\/api\/v1\/folders/, async route => {
    await new Promise(resolve => setTimeout(resolve, 15_000));
    try {
      await route.continue();
    } catch {
      // The page closed before the load finished. Nothing left to serve.
    }
  });
}

function textOf(record: MessageRecord): string {
  try {
    const parsed = JSON.parse(record.content_json) as unknown;
    return typeof parsed === 'string' ? parsed : JSON.stringify(parsed);
  } catch {
    return record.content_json;
  }
}

test('the first message lands in the conversation the route names', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const connection = await createConnection(request);
  const routed = await createConversation(request);

  await holdTheWorkspaceOpen(page);
  await page.goto(`/#/chat/${routed.id}`);
  await chooseModel(page, connection.name, 'bot-model');

  // No wait for the chat header. The message goes now, into the window where
  // the route has not been applied.
  await send(page, 'The first message must reach the routed conversation.');

  // The routed conversation is the only conversation and it carries the run.
  // A message that left it left a second conversation behind, and the poll
  // reports both that conversation's id and the routed conversation's status.
  await expect
    .poll(async () => {
      const ids = (await listConversations(request)).map(item => item.id);
      const latest = await (await request.get(`/api/v1/conversations/${routed.id}/latest-run`)).json() as RunPayload | null;
      const status = latest?.status ?? 'none';
      if (status === 'completed' && ids.length === 1 && ids[0] === routed.id) return 'routed and complete';
      return `ids=[${ids.join(' ')}] status=${status}`;
    }, { timeout: 60_000, intervals: [500] })
    .toBe('routed and complete');

  const latest = await (await request.get(`/api/v1/conversations/${routed.id}/latest-run`)).json() as RunPayload | null;
  expect(latest?.conversation_id).toBe(routed.id);

  // The owner's message is in the routed conversation.
  const detail = await (await request.get(`/api/v1/conversations/${routed.id}`)).json() as { messages: MessageRecord[] };
  const ownerMessage = detail.messages.find(message => message.role === 'user');
  expect(ownerMessage).toBeTruthy();
  expect(textOf(ownerMessage!)).toContain('The first message must reach the routed conversation.');

  await expect(page).toHaveURL(new RegExp(`#/chat/${routed.id}`));
  await page.screenshot({ path: resolve(evidence, '01-first-message-routed.png'), fullPage: false });
});

test('a bot conversation receives the first message and the bot adopts the model', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const connection = await createConnection(request);
  const bot = await createBot(request, 'Routed bot');

  await holdTheWorkspaceOpen(page);
  await page.goto(`/#/chat/${bot.conversation_id}`);
  await chooseModel(page, connection.name, 'bot-model');
  await send(page, 'Hello, this is the first message.');

  // The owner run is what binds the bot's model. A message that landed in a
  // second conversation would leave the bot with no binding at all, and every
  // wake the bot schedules would be skipped with no_model.
  //
  // A bot's own conversation is not in the conversation list: the store hides
  // bot and agent conversations from it. So an empty list is the correct
  // answer here, and any id in it is a conversation the client made for
  // itself.
  await expect
    .poll(async () => {
      const ids = (await listConversations(request)).map(item => item.id);
      const record = await (await request.get(`/api/v1/bots/${bot.id}`)).json() as BotPayload;
      const model = record.model_id ?? 'none';
      if (model === 'bot-model' && ids.length === 0) return 'bound and alone';
      return `ids=[${ids.join(' ')}] model=${model}`;
    }, { timeout: 60_000, intervals: [500] })
    .toBe('bound and alone');

  const record = await (await request.get(`/api/v1/bots/${bot.id}`)).json() as BotPayload;
  expect(record.model_connection_id).toBe(connection.id);

  await expect(page.locator('.message.message--assistant').last()).toContainText('Noted.', { timeout: 30_000 });
  await page.screenshot({ path: resolve(evidence, '02-bot-first-message-routed.png'), fullPage: false });
});

test('a genuine new chat still makes its own conversation on the first message', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const connection = await createConnection(request);

  await holdTheWorkspaceOpen(page);
  await page.goto('/#/chat');
  await chooseModel(page, connection.name, 'bot-model');
  await send(page, 'A new chat makes its own conversation.');

  // The conversation the client made for itself arrives a moment after the
  // send, so the list is polled rather than read once.
  await expect
    .poll(async () => (await listConversations(request)).length, { timeout: 60_000, intervals: [250] })
    .toBe(1);
  const conversations = await listConversations(request);
  const created = conversations[0];
  expect(created.id).not.toBe('');

  await expect
    .poll(async () => {
      const latest = await (await request.get(`/api/v1/conversations/${created.id}/latest-run`)).json() as RunPayload | null;
      return latest?.status ?? 'none';
    }, { timeout: 60_000, intervals: [500] })
    .toBe('completed');

  await expect(page).toHaveURL(new RegExp(`#/chat/${created.id}`));
  await page.screenshot({ path: resolve(evidence, '03-new-chat-still-creates.png'), fullPage: false });
});