import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { mockProviderUrl } from './test-config';
import { gotoSettings } from './settings-nav';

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

async function createConnection(request: APIRequestContext): Promise<{ id: string; name: string }> {
  const response = await request.post('/api/v1/connections', {
    headers,
    data: { name: 'M022 mock ' + Date.now(), base_url: mockProviderUrl }
  });
  expect(response.status()).toBe(201);
  return await response.json() as { id: string; name: string };
}

async function pauseBot(request: APIRequestContext, botId: string): Promise<void> {
  const response = await request.post('/api/v1/bots/' + botId + '/pause', {
    headers: { Origin: origin }
  });
  expect(response.ok(), await response.text()).toBe(true);
}

async function openBotMemory(page: Page, bot: BotRecord) {
  await gotoSettings(page, 'bots');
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

// M027: a stored task result that admission can resolve is `done` and
// `verified`. The owner waiver is the public path that marks one, so the
// browser gate can build the evidence a playbook needs without a fixture.
async function verifiedTaskResult(
  request: APIRequestContext,
  groupId: string,
  agentId: string,
  title: string,
  result: string
): Promise<string> {
  const created = await request.post('/api/v1/task-groups/' + groupId + '/items', {
    headers,
    data: {
      title,
      goal: title,
      acceptance: title,
      assignee_agent_id: agentId,
      budget_tokens: 100
    }
  });
  expect(created.status()).toBe(201);
  const id = ((await created.json()) as { id: string }).id;
  const patched = await request.patch('/api/v1/task-items/' + id, {
    headers,
    data: { result_json: result }
  });
  expect(patched.status()).toBe(200);
  const waived = await request.post('/api/v1/task-items/' + id + '/waive', {
    headers,
    data: { notes: 'M027 browser gate fixture.' }
  });
  expect(waived.ok(), await waived.text()).toBe(true);
  const item = (await waived.json()) as { state: string; verification: string };
  expect(item.state).toBe('done');
  expect(item.verification).toBe('verified');
  return id;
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

test('M027 Playbooks admits a draft on per-step evidence and a distinct baseline', async ({ page, request }) => {
  const bot = await createBot(request, 'M027 admission bot');
  const root = await rootAgent(request, bot.id);

  // A task group is led by a lead agent, and a stored result is only
  // resolvable for the agent that owns it, so the lead owns the evidence and
  // the playbook it supports.
  const leadResponse = await request.post('/api/v1/agents', {
    headers,
    data: {
      parent_agent_id: root.id,
      kind: 'lead',
      lifetime: 'persistent',
      name: 'M027 lead',
      slot_budget: 2,
      daily_token_budget: 1000
    }
  });
  expect(leadResponse.status(), await leadResponse.text()).toBe(201);
  const lead = (await leadResponse.json()) as { id: string };

  // The without-candidate baseline is a stored, verified task result that
  // carries no step mapping. The step evidence is a second, distinct stored
  // result mapped to step 1 with the outcome it must carry.
  const group = await request.post('/api/v1/task-groups', {
    headers,
    data: {
      lead_agent_id: lead.id,
      title: 'M027 release check',
      goal: 'Verify the signed release package.',
      priority: 3,
      budget_tokens: 1000
    }
  });
  expect(group.status(), await group.text()).toBe(201);
  const groupId = ((await group.json()) as { id: string }).id;

  const baselineId = await verifiedTaskResult(request, groupId, lead.id, 'M027 baseline result', '{"success":true}');
  const stepId = await verifiedTaskResult(request, groupId, lead.id, 'M027 step result', '{"success":true}');

  const created = await request.post('/api/v1/agents/' + lead.id + '/playbooks', {
    headers,
    data: {
      name: 'M027 admitted playbook',
      goal: 'Verify the signed release package.',
      preconditions: ['package is ready'],
      steps: ['Check the signed package result.'],
      evidence: [
        { kind: 'task_result', id: baselineId },
        { kind: 'task_result', id: stepId, step: 0, expected: '{"success":true}' }
      ]
    }
  });
  expect(created.status(), await created.text()).toBe(201);
  const playbook = (await created.json()) as { id: string; status: string };
  expect(playbook.status).toBe('draft');

  const admission = await request.post('/api/v1/playbooks/' + playbook.id + '/admit', {
    headers,
    data: {}
  });
  expect(admission.ok(), await admission.text()).toBe(true);
  const result = (await admission.json()) as {
    admitted: boolean;
    reason: string;
    steps_total: number;
    steps_mapped: number;
    steps_unmapped: number;
    first_missing_step: number | null;
    fixture_id: string | null;
    playbook: { status: string; replay_result: Record<string, unknown> };
  };
  expect(result.admitted).toBe(true);
  expect(result.reason).toBe('admitted');
  expect(result.steps_total).toBe(1);
  expect(result.steps_mapped).toBe(1);
  expect(result.steps_unmapped).toBe(0);
  expect(result.first_missing_step).toBeNull();
  expect(result.fixture_id).toBe(baselineId);
  expect(result.playbook.status).toBe('active');
  // The admission is stored evidence, not an execution.
  expect(result.playbook.replay_result.provider_called).toBe(false);
  expect(result.playbook.replay_result.executed).toBe(false);
  expect(result.playbook.replay_result.method).toBe('per_step_stored_evidence_v1');

  await page.goto('/#/agents/' + lead.id);
  const agentMemory = page.getByRole('region', { name: 'Agent memory' });
  await expect(agentMemory).toBeVisible();
  const playbooks = agentMemory.getByRole('region', { name: 'Playbooks' });
  await expect(playbooks).toBeVisible();
  const card = playbooks.locator('.playbook-card').filter({ hasText: 'M027 admitted playbook' });
  await expect(card).toContainText('active');
  await expect(card).toContainText('1 of 1 steps have stored evidence.');
  await expect(card).not.toContainText('Not yet admitted');
  await expect(card).toContainText('Successes: 1');
  await mkdir(evidence027, { recursive: true });
  await playbooks.scrollIntoViewIfNeeded();
  await page.screenshot({ path: resolve(evidence027, '02-playbook-admitted.png'), fullPage: false });
});

test('M022 Harness records a passed, a reverted and an unmeasured canary row', async ({ page, request }) => {
  // A passed window keeps the candidate; a regression reverts it; an
  // unmeasured window is kept after its one extension. Each scenario runs on
  // its own bot, because the owner decision log is byte-bounded and one log
  // cannot carry three full canary samples.
  const scenarios = [
    { outcome: 'passed', canary: 'passed', decision: 'kept' },
    { outcome: 'regressed', canary: 'regressed', decision: 'reverted' },
    { outcome: 'unmeasured', canary: 'unmeasured', decision: 'kept' }
  ];
  await mkdir(evidence022, { recursive: true });
  for (const scenario of scenarios) {
    const scenarioBot = await createBot(request, 'M022 canary ' + scenario.outcome);
    const scenarioConnection = await createConnection(request);
    const scenarioBound = await request.patch('/api/v1/bots/' + scenarioBot.id, {
      headers,
      data: { model_connection_id: scenarioConnection.id, model_id: 'bot-model' }
    });
    expect(scenarioBound.status(), await scenarioBound.text()).toBe(200);
    const response = await request.post('/__test/memory-harness/canary', {
      headers,
      data: { bot_id: scenarioBot.id, outcome: scenario.outcome }
    });
    expect(response.ok(), await response.text()).toBe(true);
    const result = await response.json() as { decision: string; canary_result: string };
    expect(result.canary_result).toBe(scenario.canary);
    expect(result.decision).toBe(scenario.decision);

    await gotoSettings(page, 'bots');
    const scenarioMemory = page.locator('[data-bot-memory="' + scenarioBot.id + '"]');
    await expect(scenarioMemory).toBeVisible();
    await scenarioMemory.getByRole('button', { name: 'Show memory for ' + scenarioBot.name }).click();
    const harness = scenarioMemory.locator('[data-memory-harness="' + scenarioBot.id + '"]');
    await expect(harness).toBeVisible();
    await expect(harness).toContainText('Canary ' + scenario.canary);
    await expect(harness).toContainText(scenario.decision + ' · ' + scenario.canary);
    if (scenario.outcome === 'unmeasured') {
      await expect(harness).toContainText('Unmeasured: fewer_than_20_snapshots');
    }
    await harness.scrollIntoViewIfNeeded();
    await page.screenshot({
      path: resolve(evidence022, '02-harness-canary-' + scenario.outcome + '.png'),
      fullPage: false
    });
  }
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
