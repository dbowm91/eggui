import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/autonomy/004/screenshots');

type BotRecord = { id: string };
type AgentRecord = {
  id: string;
  name: string;
  bot_id: string | null;
  parent_agent_id: string | null;
  folder_id: string | null;
  state: string;
};
type AgentNode = AgentRecord & { children: AgentNode[] };
type GroupDetail = { group: { id: string; title: string; state: string; lead_agent_id: string; repurposed_from_group_id: string | null } };
type QueueRow = { id: string; kind: string; group_id: string | null; group_title: string | null; item_id: string | null; reason: string; created_at_ms: number };

test.describe.configure({ timeout: 120_000 });

async function reset(request: APIRequestContext) {
  const bots = await (await request.get('/api/v1/bots')).json() as BotRecord[];
  for (const bot of bots) await request.delete('/api/v1/bots/' + bot.id, { headers: { Origin: origin } });
  const conversations = await (await request.get('/api/v1/conversations?include_archived=true&limit=200&offset=0')).json() as Array<{ id: string }>;
  for (const conversation of conversations) await request.delete('/api/v1/conversations/' + conversation.id, { headers: { Origin: origin } });
}

test.beforeEach(async ({ request }) => reset(request));

async function createAgent(request: APIRequestContext, parentAgentId: string, name: string, kind: 'lead' | 'subagent', slotBudget: number, dailyBudget = 20_000): Promise<AgentRecord> {
  const response = await request.post('/api/v1/agents', {
    headers,
    data: { parent_agent_id: parentAgentId, kind, lifetime: 'persistent', name, slot_budget: slotBudget, daily_token_budget: dailyBudget }
  });
  if (response.status() !== 201) throw new Error('Could not create agent ' + name + ': ' + await response.text());
  return await response.json() as AgentRecord;
}

async function createGroup(request: APIRequestContext, leadAgentId: string) {
  const response = await request.post('/api/v1/task-groups', {
    headers,
    data: { lead_agent_id: leadAgentId, parent_group_id: null, title: 'A004 lifecycle group', goal: 'Exercise lifecycle routes', priority: 3, budget_tokens: 20_000, deadline_ms: null }
  });
  expect(response.status()).toBe(201);
  const group = await response.json() as { id: string; state: string };
  if (group.state !== 'active') {
    const resumed = await request.post('/api/v1/task-groups/' + group.id + '/resume', { headers });
    expect(resumed.ok()).toBe(true);
  }
  return group;
}

async function expectDialog(page: Page, buttonName: string, retainedText: string) {
  let message = '';
  page.once('dialog', dialog => {
    message = dialog.message();
    void dialog.accept();
  });
  await page.getByRole('button', { name: buttonName, exact: true }).click();
  expect(message).toContain(retainedText);
}

test('owner-facing agent lifecycle, paused slots, move, repurpose and supersede', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const botResponse = await request.post('/api/v1/bots', { headers, data: { name: 'A004 root' } });
  expect(botResponse.status()).toBe(201);
  const bot = await botResponse.json() as BotRecord;
  const roots = await (await request.get('/api/v1/agents')).json() as AgentNode[];
  const root = roots.find(agent => agent.bot_id === bot.id);
  expect(root).toBeDefined();
  const rootBudget = await request.patch('/api/v1/agents/' + root!.id, { headers, data: { slot_budget: 20 } });
  expect(rootBudget.ok()).toBe(true);

  const lead = await createAgent(request, root!.id, 'Lifecycle lead', 'lead', 2, 100_000);
  const producer = await createAgent(request, lead.id, 'Producer specialist', 'subagent', 0);
  const reviewer = await createAgent(request, lead.id, 'Review specialist', 'subagent', 0);
  const destination = await createAgent(request, root!.id, 'Destination lead', 'lead', 2, 100_000);
  const group = await createGroup(request, lead.id);

  // A paused specialist releases its slot; another can be resumed afterward.
  const pauseReviewer = await request.post('/api/v1/agents/' + reviewer.id + '/pause', { headers });
  expect(pauseReviewer.ok()).toBe(true);
  const pauseProducer = await request.post('/api/v1/agents/' + producer.id + '/pause', { headers });
  expect(pauseProducer.ok()).toBe(true);
  const activateReviewer = await request.post('/api/v1/agents/' + reviewer.id + '/resume', { headers });
  expect(activateReviewer.ok()).toBe(true);

  const noteResponse = await request.post('/api/v1/agents/' + producer.id + '/notes', {
    headers,
    data: { author_agent_id: lead.id, body: 'Retain the specialist calibration note.', tags: 'handoff' }
  });
  expect(noteResponse.status()).toBe(201);
  const beforeMove = await (await request.get('/api/v1/agents/' + producer.id)).json() as { agent: AgentRecord };
  const move = await request.post('/api/v1/agents/' + producer.id + '/lifecycle', {
    headers,
    data: { action: 'move', reason: 'Move the specialist to the destination lead.', new_parent_agent_id: destination.id }
  });
  expect(move.ok()).toBe(true);
  const afterMove = await (await request.get('/api/v1/agents/' + producer.id)).json() as { agent: AgentRecord };
  expect(afterMove.agent.parent_agent_id).toBe(destination.id);
  expect(afterMove.agent.folder_id).toBe(beforeMove.agent.folder_id);
  const notes = await (await request.get('/api/v1/agents/' + producer.id + '/notes?viewer_agent_id=' + root!.id)).json() as Array<{ body: string }>;
  expect(notes.some(note => note.body === 'Retain the specialist calibration note.')).toBe(true);

  const queue = await (await request.get('/api/v1/owner-queue?root_agent_id=' + root!.id)).json() as QueueRow[];
  expect(queue).toEqual([]);

  await page.goto('/#/agents');
  await expect(page.getByRole('heading', { name: 'Agents', exact: true, level: 1 })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Owner queue' })).toBeVisible();
  await expect(page.getByText('No items need owner attention.')).toBeVisible();
  const queueAccessibility = await new AxeBuilder({ page }).include('.agents-page').analyze();
  const queueViolations = queueAccessibility.violations.flatMap(violation => violation.nodes.map(node => ({ id: violation.id, target: node.target, failure: node.failureSummary })));
  expect(queueViolations, JSON.stringify(queueViolations)).toEqual([]);
  await page.getByRole('heading', { name: 'Owner queue' }).scrollIntoViewIfNeeded();
  await page.screenshot({ path: resolve(evidence, 'agents-owner-queue-empty.png'), fullPage: true });

  await page.goto('/#/agents/' + lead.id);
  await expect(page.getByRole('heading', { name: 'Lifecycle lead' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Pause agent', exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Archive agent', exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Repurpose agent', exact: true })).toBeVisible();
  await expect(page.getByLabel('Supersede with')).toBeVisible();

  const accessibility = await new AxeBuilder({ page }).include('.agents-page').analyze();
  const violations = accessibility.violations.flatMap(violation => violation.nodes.map(node => ({ id: violation.id, target: node.target, failure: violation.failureSummary })));
  expect(violations, JSON.stringify(violations)).toEqual([]);
  await page.screenshot({ path: resolve(evidence, 'agents-owner-surface-lifecycle.png'), fullPage: true });

  await expectDialog(page, 'Pause agent', 'memory folder, and notes are retained');
  await expect(page.locator('.agent-detail .agent-state')).toHaveAttribute('data-state', 'paused');
  await expectDialog(page, 'Resume agent', 'memory folder and notes are retained');
  await expect(page.locator('.agent-detail .agent-state')).toHaveAttribute('data-state', 'active');

  const repurposeMessages: string[] = [];
  const handleRepurposeDialog = async (dialog: import('@playwright/test').Dialog) => {
    repurposeMessages.push(dialog.message());
    if (dialog.type() === 'prompt') await dialog.accept('Own the follow-up review');
    else await dialog.accept();
  };
  page.on('dialog', handleRepurposeDialog);
  const repurposeResponse = page.waitForResponse(response => response.request().method() === 'POST' && response.url().includes('/api/v1/agents/' + lead.id + '/lifecycle'));
  await page.getByRole('button', { name: 'Repurpose agent', exact: true }).click();
  expect((await repurposeResponse).ok()).toBe(true);
  page.off('dialog', handleRepurposeDialog);
  expect(repurposeMessages[0]).toContain('New goal');
  expect(repurposeMessages[1]).toContain('memory folder and notes are retained');
  const refreshed = await (await request.get('/api/v1/agents/' + lead.id)).json() as { agent: AgentRecord; groups: Array<{ id: string; state: string; repurposed_from_group_id: string | null }> };
  expect(refreshed.groups.some(entry => entry.id === group.id && entry.state === 'archived')).toBe(true);
  const newGroup = refreshed.groups.find(entry => entry.repurposed_from_group_id === group.id);
  expect(newGroup).toBeDefined();
  expect(refreshed.agent.folder_id).toBe(lead.folder_id);

  await page.getByLabel('Supersede with').selectOption({ label: 'Destination lead' });
  let supersedeMessage = '';
  page.once('dialog', dialog => {
    supersedeMessage = dialog.message();
    void dialog.accept();
  });
  const supersedeResponse = page.waitForResponse(response => response.request().method() === 'POST' && response.url().includes('/api/v1/agents/' + lead.id + '/lifecycle'));
  await page.getByRole('button', { name: 'Supersede agent', exact: true }).click();
  expect((await supersedeResponse).ok()).toBe(true);
  expect(supersedeMessage).toContain('retained read-only for audit');
  await expect(page.locator('.agent-detail .agent-state')).toHaveAttribute('data-state', 'superseded');
  const reassigned = await (await request.get('/api/v1/task-groups/' + newGroup!.id)).json() as GroupDetail;
  expect(reassigned.group.lead_agent_id).toBe(destination.id);
});
