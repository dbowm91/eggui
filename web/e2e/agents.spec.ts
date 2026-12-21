import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type APIRequestContext } from '@playwright/test';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/autonomy/004/screenshots');

type BotRecord = { id: string };
type AgentRecord = {
  id: string;
  bot_id: string | null;
  conversation_id: string | null;
};
type AgentNode = AgentRecord & { children: AgentNode[] };

async function reset(request: APIRequestContext) {
  const bots = await (await request.get('/api/v1/bots')).json() as BotRecord[];
  for (const bot of bots) {
    await request.delete('/api/v1/bots/' + bot.id, { headers: { Origin: origin } });
  }
  const conversations = await (await request.get('/api/v1/conversations?include_archived=true&limit=200&offset=0')).json() as Array<{ id: string }>;
  for (const conversation of conversations) {
    await request.delete('/api/v1/conversations/' + conversation.id, { headers: { Origin: origin } });
  }
}

async function createAgent(request: APIRequestContext, parentAgentId: string, name: string, slotBudget: number) {
  const response = await request.post('/api/v1/agents', {
    headers,
    data: {
      parent_agent_id: parentAgentId,
      kind: 'lead',
      lifetime: 'persistent',
      name,
      slot_budget: slotBudget,
      daily_token_budget: 0
    }
  });
  expect(response.status()).toBe(201);
  return await response.json() as AgentRecord;
}

test.beforeEach(async ({ request }) => reset(request));

test('three-level agent tree is keyboard accessible, releases paused slots, and hides lead chats', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });

  // Keep one ordinary conversation in Recents so the hidden-agent assertion is meaningful.
  const ordinaryResponse = await request.post('/api/v1/conversations', { headers, data: {} });
  expect(ordinaryResponse.status()).toBe(201);
  const ordinary = await ordinaryResponse.json() as { id: string };
  const titled = await request.patch('/api/v1/conversations/' + ordinary.id, {
    headers, data: { title: 'Visible ordinary chat' }
  });
  expect(titled.ok()).toBe(true);

  const botResponse = await request.post('/api/v1/bots', { headers, data: { name: 'Hierarchy root' } });
  expect(botResponse.status()).toBe(201);
  const bot = await botResponse.json() as BotRecord;
  const roots = await (await request.get('/api/v1/agents')).json() as AgentNode[];
  const root = roots.find(agent => agent.bot_id === bot.id);
  expect(root).toBeDefined();
  const rootBudget = await request.patch('/api/v1/agents/' + root!.id, {
    headers, data: { slot_budget: 4 }
  });
  expect(rootBudget.ok()).toBe(true);

  const lead = await createAgent(request, root!.id, 'Route lead', 2);
  await createAgent(request, lead.id, 'Sub-lead', 0);

  const conversations = await (await request.get('/api/v1/conversations?limit=100&offset=0')).json() as Array<{ id: string }>;
  expect(conversations.some(conversation => conversation.id === lead.conversation_id)).toBe(false);

  await page.goto('/#/agents');
  await expect(page.getByRole('heading', { name: 'Agents', exact: true, level: 1 })).toBeVisible();
  // The hierarchy lives under the Agents tab of the console.
  await page.getByRole('tab', { name: 'Agents' }).click();
  await expect(page.locator('.agent-card')).toHaveCount(3);
  await expect(page.locator('#agents-panel-agents').getByRole('link', { name: 'Sub-lead', exact: true })).toBeVisible();
  await expect(page.locator('#sidebar-recents-list [data-conversation-id="' + ordinary.id + '"]')).toBeVisible();
  await expect(page.locator('#sidebar-recents-list [data-conversation-id="' + lead.conversation_id + '"]')).toHaveCount(0);
  await expect(page.locator('.agent-card').first()).toContainText('3 used of 4 · 1 available');

  const accessibility = await new AxeBuilder({ page }).include('.agents-page').analyze();
  const contrastIssues = accessibility.violations.flatMap(violation => violation.nodes.map(node => ({ id: violation.id, target: node.target, failure: node.failureSummary })));
  expect(contrastIssues, JSON.stringify(contrastIssues)).toEqual([]);
  await page.screenshot({ path: resolve(evidence, 'agents-three-level-tree.png'), fullPage: true });

  // Agent links work with keyboard activation, not only pointer clicks.
  const leadLink = page.locator('#agents-panel-agents').getByRole('link', { name: 'Route lead', exact: true });
  await leadLink.focus();
  await expect(leadLink).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL('/#/agents/' + lead.id);
  await expect(page.getByRole('heading', { name: 'Agent overview' })).toBeVisible();

  const paused = await request.post('/api/v1/agents/' + lead.id + '/pause', { headers: { Origin: origin } });
  expect(paused.ok()).toBe(true);
  await page.goto('/#/agents');
  await expect(page.locator('.agent-card').first()).toContainText('0 used of 4 · 4 available');
  await expect(page.locator('.agent-state[data-state="paused"]')).toHaveCount(2);
});
