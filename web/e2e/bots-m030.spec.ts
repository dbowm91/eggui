import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext } from '@playwright/test';
import { mockProviderUrl } from './test-config';
import { gotoSettings } from './settings-nav';

// Bots M030 browser gate: the owner turns a completed run into a playbook
// draft from the bot memory panel. The capture never promotes the draft,
// never activates it and never calls a model.

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const mockBaseUrl = mockProviderUrl;
const evidence = resolve(process.cwd(), '../plans/closure/bots/030/screenshots');

test.describe.configure({ timeout: 240_000 });

type BotPayload = {
  id: string;
  name: string;
  conversation_id: string;
  state: string;
  onboarding: string;
};

type PlaybookPayload = {
  id: string;
  name: string;
  status: string;
  steps: string[];
  evidence: unknown[];
};

type AgentNode = { id: string; kind: string };

test.beforeEach(async ({ request }) => {
  // Durable background work must not leak between runs.
  const bots = await (await request.get('/api/v1/bots')).json() as BotPayload[];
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
    data: { name: `Capture mock ${Date.now()}-${Math.random().toString(16).slice(2, 8)}`, base_url: mockBaseUrl }
  });
  expect(created.status()).toBe(201);
  return await created.json() as { id: string; name: string };
}

async function createBot(request: APIRequestContext, name: string): Promise<BotPayload> {
  const created = await request.post('/api/v1/bots', { headers, data: { name } });
  expect(created.status()).toBe(201);
  return await created.json() as BotPayload;
}

test('M030 the owner captures a completed run as a playbook draft and the capture never promotes it', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const connection = await createConnection(request);
  const bot = await createBot(request, 'Capture bot');

  // The bot's wake model is bound the way the Settings editor binds it.
  const bound = await request.patch(`/api/v1/bots/${bot.id}`, {
    headers,
    data: { model_connection_id: connection.id, model_id: 'bot-model' }
  });
  expect(bound.status()).toBe(200);

  // One turn in the bot's own conversation. The fixture answers it with a
  // stored tool call, so the run holds a tool-call step the capture can use.
  const started = await request.post(`/api/v1/conversations/${bot.conversation_id}/runs`, {
    headers,
    data: {
      model_connection_id: connection.id,
      model_id: 'bot-model',
      user_content: 'Please call yourself Ada and remember the compiler task.'
    }
  });
  expect(started.status()).toBe(202);

  await expect
    .poll(async () => {
      const run = await (await request.get(`/api/v1/conversations/${bot.conversation_id}/latest-run`)).json() as { id?: string; status?: string } | null;
      return run?.status ?? 'none';
    }, { timeout: 120_000 })
    .toBe('completed');

  // The owner opens the bot memory panel in Settings.
  await gotoSettings(page, 'bots');
  const settingsRow = page.locator(`.bot-settings-row[data-bot-id="${bot.id}"]`);
  await expect(settingsRow).toBeVisible({ timeout: 20_000 });
  // The fixture renames the bot while it answers, so the toggle is found by
  // its shape rather than by the name the bot had when it was created.
  await settingsRow.getByRole('button', { name: /Show memory for/ }).click();

  const capture = settingsRow.locator('section[aria-label="Demonstration capture"]');
  await expect(capture).toBeVisible({ timeout: 20_000 });
  await expect(capture.getByRole('heading', { name: 'Demonstration capture' })).toBeVisible();
  await expect(capture).toContainText('Capture never admits or activates it.');

  // The capture button is enabled once the last completed run is resolved.
  const save = capture.getByRole('button', { name: 'Save selected run as a playbook draft' });
  await expect(save).toBeEnabled({ timeout: 30_000 });
  await save.click();

  // The outcome is shown: the draft, the redaction summary and the admission verdict.
  const result = capture.locator('.capture-result');
  await expect(result).toBeVisible({ timeout: 60_000 });
  await expect(result.locator('.capture-outcome')).toContainText(/Draft saved|Existing draft reused/);
  await expect(result.locator('.capture-outcome')).toContainText('steps');
  await expect(result).toContainText(/Admission (admitted|did not admit|was not evaluated)/);
  await page.screenshot({ path: resolve(evidence, '01-capture-outcome.png'), fullPage: false });

  // The capture writes a draft. It never admits, activates or promotes it:
  // every playbook the owner agent holds is still a draft.
  const tree = await (await request.get('/api/v1/agents', { headers })).json() as AgentNode[];
  const root = tree.find((node) => node.kind === 'main') ?? tree[0];
  expect(root).toBeTruthy();
  const playbooks = await (
    await request.get(`/api/v1/agents/${root!.id}/playbooks?viewer_agent_id=${root!.id}`, { headers })
  ).json() as PlaybookPayload[];
  expect(playbooks.length).toBeGreaterThan(0);
  for (const playbook of playbooks) {
    expect(playbook.status).toBe('draft');
  }
  const captured = playbooks.find((playbook) => playbook.name.length > 0);
  expect(captured).toBeTruthy();
  await page.screenshot({ path: resolve(evidence, '02-capture-draft-listed.png'), fullPage: false });
});
