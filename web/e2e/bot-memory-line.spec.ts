import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence022 = resolve(process.cwd(), '../plans/closure/memory/022/screenshots');
const evidence025 = resolve(process.cwd(), '../plans/closure/memory/025/screenshots');
const evidence027 = resolve(process.cwd(), '../plans/closure/memory/027/screenshots');

test.describe.configure({ timeout: 120_000 });

type BotRecord = { id: string; name: string; conversation_id: string };
type AgentNode = {
  id: string;
  bot_id: string | null;
  name: string;
  children?: AgentNode[];
};
type MemoryPolicy = {
  quota_items: number;
  quota_episodes: number;
  quota_nodes: number;
  quota_bytes: number;
  warm_episode_days: number;
  cold_episode_days: number;
  last_maintenance: { ran_at_ms: number } | null;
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

async function createBot(request: APIRequestContext, name: string): Promise<BotRecord> {
  const response = await request.post('/api/v1/bots', { headers, data: { name } });
  expect(response.status()).toBe(201);
  return await response.json() as BotRecord;
}

async function pauseBot(request: APIRequestContext, botId: string): Promise<void> {
  const response = await request.post('/api/v1/bots/' + botId + '/pause', {
    headers: { Origin: origin }
  });
  expect(response.ok(), await response.text()).toBe(true);
}

async function openBotMemory(page: Page, bot: BotRecord) {
  await page.goto('/#/settings');
  const memory = page.locator('[data-bot-memory="' + bot.id + '"]');
  await expect(memory).toBeVisible();
  await memory.getByRole('button', { name: 'Show memory for ' + bot.name }).click();
  await expect(memory.locator('.bot-memory-body')).toBeVisible();
  return memory;
}

async function rootAgent(request: APIRequestContext, botId: string): Promise<AgentNode> {
  const roots = await (await request.get('/api/v1/agents')).json() as AgentNode[];
  const root = roots.find(agent => agent.bot_id === botId);
  expect(root, 'bot root agent should exist').toBeDefined();
  return root!;
}

test('M025 Memory shows the empty maintenance state and saves bounded quota edits', async ({ page, request }) => {
  const bot = await createBot(request, 'M025 quota bot');
  // Pausing prevents the five-minute active-bot maintenance pass from replacing
  // the intended pre-first-pass state while the panel is under test.
  await pauseBot(request, bot.id);

  const initialResponse = await request.get('/api/v1/bots/' + bot.id + '/memory-policy');
  expect(initialResponse.ok()).toBe(true);
  const initial = await initialResponse.json() as MemoryPolicy;
  expect(initial.last_maintenance).toBeNull();

  const memory = await openBotMemory(page, bot);
  await expect(memory).toContainText('No maintenance pass yet.');

  const quotaInput = memory.getByLabel('Item quota for ' + bot.name);
  const nextQuota = initial.quota_items === 1_000_000 ? initial.quota_items - 1 : initial.quota_items + 1;
  await quotaInput.fill(String(nextQuota));
  await memory.getByRole('button', { name: 'Save memory quota settings for ' + bot.name }).click();
  await expect(memory).toContainText('Quotas: ' + nextQuota + ' items');
  await expect(quotaInput).toHaveValue(String(nextQuota));

  const savedResponse = await request.get('/api/v1/bots/' + bot.id + '/memory-policy');
  expect(savedResponse.ok()).toBe(true);
  const saved = await savedResponse.json() as MemoryPolicy;
  expect(saved.quota_items).toBe(nextQuota);
  await mkdir(evidence025, { recursive: true });
  await memory.scrollIntoViewIfNeeded();
  await page.screenshot({ path: resolve(evidence025, '01-memory-last-run-and-quota-round-trip.png'), fullPage: false });

  // The form refuses an out-of-range value client-side; the same invalid PATCH
  // is rejected by the public API, with the stored values left unchanged.
  const invalidQuota = 1_000_001;
  await quotaInput.fill(String(invalidQuota));
  await expect(memory.getByRole('alert')).toContainText('Item quota must be an integer from 1 to 1,000,000.');
  await expect(memory.getByRole('button', { name: 'Save memory quota settings for ' + bot.name })).toBeDisabled();
  const rejected = await request.patch('/api/v1/bots/' + bot.id + '/memory-policy', {
    headers,
    data: { quota_items: invalidQuota }
  });
  expect(rejected.status()).toBe(400);
  const keptResponse = await request.get('/api/v1/bots/' + bot.id + '/memory-policy');
  expect(keptResponse.ok()).toBe(true);
  const kept = await keptResponse.json() as MemoryPolicy;
  expect([
    kept.quota_items, kept.quota_episodes, kept.quota_nodes, kept.quota_bytes,
    kept.warm_episode_days, kept.cold_episode_days
  ]).toEqual([
    saved.quota_items, saved.quota_episodes, saved.quota_nodes, saved.quota_bytes,
    saved.warm_episode_days, saved.cold_episode_days
  ]);
  await expect(memory).toContainText('Quotas: ' + nextQuota + ' items');
  await page.screenshot({ path: resolve(evidence025, '02-memory-out-of-range-refused.png'), fullPage: false });
});

test('M027 Playbooks renders partially mapped and legacy drafts without promoting them', async ({ page, request }) => {
  const bot = await createBot(request, 'M027 playbook bot');
  const root = await rootAgent(request, bot.id);
  const instructionId = 'M027-E2E-OWNER-INSTRUCTION';
  const ownerInstruction = instructionId + ': stored observation is the expected outcome.';
  const updatedRoot = await request.patch('/api/v1/agents/' + root.id, {
    headers,
    data: { instructions: ownerInstruction }
  });
  expect(updatedRoot.ok(), await updatedRoot.text()).toBe(true);

  const missingStepName = 'M027 partially mapped draft';
  const missingStep = await request.post('/api/v1/agents/' + root.id + '/playbooks', {
    headers,
    data: {
      name: missingStepName,
      goal: 'Show stored evidence coverage and a missing step.',
      steps: ['Read the owner instruction.', 'Compare the result with the expected outcome.'],
      evidence: [{
        kind: 'owner_instruction',
        id: instructionId,
        step: 0,
        expected: 'stored observation'
      }]
    }
  });
  expect(missingStep.status()).toBe(201);

  const legacyName = 'M027 legacy draft';
  const legacy = await request.post('/api/v1/agents/' + root.id + '/playbooks', {
    headers,
    data: {
      name: legacyName,
      goal: 'Keep an old evidence reference as a draft.',
      steps: ['Review the stored owner instruction.'],
      evidence: [{ kind: 'owner_instruction', id: instructionId }]
    }
  });
  expect(legacy.status()).toBe(201);

  await page.goto('/#/agents/' + root.id);
  const agentMemory = page.getByRole('region', { name: 'Agent memory' });
  await expect(agentMemory).toBeVisible();
  const playbooks = agentMemory.getByRole('region', { name: 'Playbooks' });
  await expect(playbooks).toBeVisible();

  const partialCard = playbooks.locator('.playbook-card').filter({ hasText: missingStepName });
  await expect(partialCard).toContainText('draft');
  await expect(partialCard).toContainText('1 of 2 steps have stored evidence.');
  await expect(partialCard).toContainText('First missing step 2: Compare the result with the expected outcome.');
  await expect(partialCard).not.toContainText('Needs per-step evidence.');

  const legacyCard = playbooks.locator('.playbook-card').filter({ hasText: legacyName });
  await expect(legacyCard).toContainText('draft');
  await expect(legacyCard).toContainText('0 of 1 steps have stored evidence.');
  await expect(legacyCard).toContainText('Needs per-step evidence.');
  await expect(legacyCard).toContainText('Not yet admitted — not available for retrieval.');

  await mkdir(evidence027, { recursive: true });
  await playbooks.scrollIntoViewIfNeeded();
  await page.screenshot({ path: resolve(evidence027, '01-playbook-draft-step-evidence.png'), fullPage: false });
});

test('M022 Harness exposes the empty decision state before a canary window exists', async ({ page, request }) => {
  const bot = await createBot(request, 'M022 canary bot');
  await pauseBot(request, bot.id);
  const memory = await openBotMemory(page, bot);
  const harness = memory.locator('[data-memory-harness="' + bot.id + '"]');
  await expect(harness).toBeVisible();
  await expect(harness).toContainText('No harness decisions yet.');

  const logResponse = await request.get('/api/v1/bots/' + bot.id + '/memory-harness/log');
  expect(logResponse.ok()).toBe(true);
  const log = await logResponse.json() as { decisions: unknown[] };
  expect(log.decisions).toEqual([]);

  await mkdir(evidence022, { recursive: true });
  await harness.scrollIntoViewIfNeeded();
  await page.screenshot({ path: resolve(evidence022, '01-harness-before-canary-window.png'), fullPage: false });
});
