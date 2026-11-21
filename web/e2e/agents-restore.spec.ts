import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext } from '@playwright/test';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/agents/001/screenshots');

type BotRecord = { id: string; name: string; state: string };
type AgentRecord = { id: string; bot_id: string | null; name: string; kind: string; state: string; parent_agent_id: string | null };
type AgentNode = AgentRecord & { children: AgentNode[] };

test.describe.configure({ timeout: 120_000 });

async function reset(request: APIRequestContext) {
  const bots = await (await request.get('/api/v1/bots')).json() as BotRecord[];
  for (const bot of bots) await request.delete('/api/v1/bots/' + bot.id, { headers: { Origin: origin } });
  const conversations = await (await request.get('/api/v1/conversations?include_archived=true&limit=200&offset=0')).json() as Array<{ id: string }>;
  for (const conversation of conversations) await request.delete('/api/v1/conversations/' + conversation.id, { headers: { Origin: origin } });
}

test.beforeEach(async ({ request }) => reset(request));

async function createBot(request: APIRequestContext, name: string): Promise<BotRecord> {
  const created = await request.post('/api/v1/bots', { headers, data: { name } });
  expect(created.status()).toBe(201);
  return await created.json() as BotRecord;
}

async function rootOf(request: APIRequestContext, botId: string): Promise<AgentRecord> {
  const roots = await (await request.get('/api/v1/agents')).json() as AgentNode[];
  const root = roots.find(agent => agent.bot_id === botId);
  expect(root, 'the bot has a root agent').toBeDefined();
  return root!;
}

async function createAgent(request: APIRequestContext, parentAgentId: string, name: string): Promise<AgentRecord> {
  const created = await request.post('/api/v1/agents', {
    headers,
    data: { parent_agent_id: parentAgentId, kind: 'lead', lifetime: 'persistent', name, slot_budget: 2, daily_token_budget: 50_000 }
  });
  expect(created.status()).toBe(201);
  return await created.json() as AgentRecord;
}

test('the agents tab lists a retired bot and an archived agent and restores both', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const bot = await createBot(request, 'Restore bot');
  const root = await rootOf(request, bot.id);
  await request.patch('/api/v1/agents/' + root.id, { headers, data: { slot_budget: 10, daily_token_budget: 500_000 } });
  const lead = await createAgent(request, root.id, 'Archived lead');
  const archived = await request.post('/api/v1/agents/' + lead.id + '/lifecycle', {
    headers,
    data: { action: 'archive', reason: 'Archived to prove the restore path.' }
  });
  expect(archived.ok()).toBe(true);

  const retiredBot = await createBot(request, 'Retired bot');
  const retire = await request.post('/api/v1/bots/' + retiredBot.id + '/retire', { headers });
  expect(retire.ok()).toBe(true);

  await page.goto('/#/agents');
  await page.getByRole('tab', { name: 'Agents' }).click();
  await expect(page.getByRole('heading', { name: 'Retired agents' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Restore Archived lead' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Restore Retired bot' })).toBeVisible();
  await page.screenshot({ path: resolve(evidence, '01-retired-agents.png'), fullPage: true });

  // The console updates its own tree optimistically, so the server is the
  // authority: the state is polled instead of read once after the click.
  await page.getByRole('button', { name: 'Restore Archived lead' }).click();
  await expect(page.getByRole('button', { name: 'Restore Archived lead' })).toHaveCount(0);
  await expect.poll(async () => {
    const restored = await (await request.get('/api/v1/agents/' + lead.id)).json() as { agent: AgentRecord };
    return restored.agent.state;
  }, { timeout: 15_000 }).toBe('active');

  // The retired bot is re-enlisted, so it returns to the sidebar.
  await page.getByRole('button', { name: 'Restore Retired bot' }).click();
  await expect(page.getByRole('button', { name: 'Restore Retired bot' })).toHaveCount(0);
  await expect.poll(async () => {
    const bots = await (await request.get('/api/v1/bots')).json() as BotRecord[];
    return bots.find(entry => entry.id === retiredBot.id)?.state;
  }, { timeout: 15_000 }).toBe('active');
  await expect(page.locator('.bot-row', { hasText: 'Retired bot' })).toBeVisible();

  // The agent page offers the restore for a retired agent, and the actions
  // the server refuses for one are not offered.
  await request.post('/api/v1/agents/' + lead.id + '/lifecycle', {
    headers,
    data: { action: 'archive', reason: 'Archived again to prove the detail page.' }
  });
  await page.goto('/#/agents/' + lead.id);
  await expect(page.getByRole('button', { name: 'Restore agent' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Archive agent' })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Delete agent' })).toHaveCount(0);
  page.once('dialog', dialog => { void dialog.accept(); });
  await page.getByRole('button', { name: 'Restore agent' }).click();
  await expect(page.locator('.agent-detail .agent-state')).toHaveAttribute('data-state', 'active');
  await page.screenshot({ path: resolve(evidence, '02-restored-agent.png'), fullPage: true });
});
