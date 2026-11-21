import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext } from '@playwright/test';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/agents/002/screenshots');

type BotRecord = { id: string; name: string; state: string };
type AgentRecord = { id: string; bot_id: string | null; name: string; kind: string; state: string };
type AgentNode = AgentRecord & { children: AgentNode[] };
type AgentTeam = {
  root_agent_id: string; root_name: string; bot_name: string | null;
  autonomous: boolean; slot_budget: number; slots_used: number;
  daily_token_budget: number; spent_tokens_today: number;
  leads: { id: string; name: string; kind: string; state: string }[];
  agents: { id: string; name: string; kind: string }[];
};

test.describe.configure({ timeout: 120_000 });

async function reset(request: APIRequestContext) {
  const bots = await (await request.get('/api/v1/bots')).json() as BotRecord[];
  for (const bot of bots) await request.delete('/api/v1/bots/' + bot.id, { headers: { Origin: origin } });
  const conversations = await (await request.get('/api/v1/conversations?include_archived=true&limit=200&offset=0')).json() as Array<{ id: string }>;
  for (const conversation of conversations) await request.delete('/api/v1/conversations/' + conversation.id, { headers: { Origin: origin } });
}

test.beforeEach(async ({ request }) => reset(request));

async function teamsOf(request: APIRequestContext): Promise<AgentTeam[]> {
  const response = await request.get('/api/v1/agents/teams');
  expect(response.ok()).toBe(true);
  return (await response.json() as { teams: AgentTeam[] }).teams;
}

test('a main bot decides for itself and the agents tab shows the team under it', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const created = await request.post('/api/v1/bots', { headers, data: { name: 'Autonomous bot' } });
  expect(created.status()).toBe(201);
  const bot = await created.json() as BotRecord;
  const roots = await (await request.get('/api/v1/agents')).json() as AgentNode[];
  const root = roots.find(node => node.bot_id === bot.id);
  expect(root, 'the bot has a root agent').toBeDefined();

  // The defaults are permissive: room for a team and a billion tokens a day.
  const team = (await teamsOf(request)).find(entry => entry.root_agent_id === root!.id);
  expect(team?.slot_budget).toBe(20);
  expect(team?.daily_token_budget).toBe(1_000_000_000);
  expect(team?.autonomous).toBe(true);

  // A group lead belongs to the main bot it works for.
  const lead = await request.post('/api/v1/agents', {
    headers,
    data: { parent_agent_id: root!.id, kind: 'lead', lifetime: 'persistent', name: 'Team lead', slot_budget: 1, daily_token_budget: 1_000 }
  });
  expect(lead.status()).toBe(201);
  const withLead = (await teamsOf(request)).find(entry => entry.root_agent_id === root!.id);
  expect(withLead?.leads.map(entry => entry.name)).toContain('Team lead');

  await page.goto('/#/agents');
  await expect(page.getByRole('tab', { name: 'Teams' })).toBeVisible();
  await expect(page.getByRole('tab', { name: 'Agents' })).toBeVisible();
  await expect(page.getByRole('tab', { name: 'Memory' })).toBeVisible();
  await expect(page.getByRole('tab', { name: 'Activity' })).toBeVisible();
  await expect(page.getByText('Autonomous bot').first()).toBeVisible();
  await expect(page.getByText('Team lead').first()).toBeVisible();
  await expect(page.locator('.autonomy-badge[data-autonomous="true"]')).toBeVisible();
  await page.screenshot({ path: resolve(evidence, '01-teams.png'), fullPage: true });

  // The memory tab is the memory of one agent, chosen by the owner.
  await page.getByRole('tab', { name: 'Memory' }).click();
  await expect(page.locator('#memory-agent-picker')).toBeVisible();
  await expect(page.locator('.agent-memory')).toBeVisible();
  await page.screenshot({ path: resolve(evidence, '02-memory.png'), fullPage: true });

  // The activity tab shows what the main agent did.
  await request.patch('/api/v1/agents/' + root!.id, { headers, data: { slot_budget: 12 } });
  await page.getByRole('tab', { name: 'Activity' }).click();
  await expect(page.locator('#activity-agent-picker')).toBeVisible();
  await expect.poll(async () => page.locator('.activity-list li').count(), { timeout: 15_000 }).toBeGreaterThan(0);
  await page.screenshot({ path: resolve(evidence, '03-activity.png'), fullPage: true });

  // The owner can still take one tool away from this bot.
  const denied = await request.post('/api/v1/bots/' + bot.id + '/capabilities/deny', {
    headers,
    data: { capability: 'mcp_server:notes' }
  });
  expect(denied.ok()).toBe(true);
  const capabilities = await (await request.get('/api/v1/bots/' + bot.id + '/capabilities')).json() as { autonomous: boolean; denied: { capability: string }[] };
  expect(capabilities.autonomous).toBe(true);
  expect(capabilities.denied.map(entry => entry.capability)).toContain('mcp_server:notes');
});
