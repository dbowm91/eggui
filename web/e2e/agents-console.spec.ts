import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/autonomy/007/screenshots');

type BotRecord = { id: string };
type AgentRecord = { id: string; bot_id: string | null; name: string; parent_agent_id: string | null; slot_budget: number; folder_id: string | null };
type AgentNode = AgentRecord & { children: AgentNode[] };
type GroupRecord = { id: string; state: string };
type TaskItem = { id: string; state: string; waived_by_owner: boolean };
type QueueRow = { id: string; kind: string; group_id: string | null; group_title: string | null; item_id: string | null; agent_id: string | null; reason: string; created_at_ms: number };

test.describe.configure({ timeout: 120_000 });

async function reset(request: APIRequestContext) {
  const bots = await (await request.get('/api/v1/bots')).json() as BotRecord[];
  for (const bot of bots) await request.delete('/api/v1/bots/' + bot.id, { headers: { Origin: origin } });
  const conversations = await (await request.get('/api/v1/conversations?include_archived=true&limit=200&offset=0')).json() as Array<{ id: string }>;
  for (const conversation of conversations) await request.delete('/api/v1/conversations/' + conversation.id, { headers: { Origin: origin } });
}

test.beforeEach(async ({ request }) => reset(request));

async function createAgent(request: APIRequestContext, parentAgentId: string, name: string, kind: 'lead' | 'subagent', slotBudget: number, dailyTokenBudget = 0): Promise<AgentRecord> {
  const response = await request.post('/api/v1/agents', {
    headers,
    data: { parent_agent_id: parentAgentId, kind, lifetime: 'persistent', name, slot_budget: slotBudget, daily_token_budget: dailyTokenBudget }
  });
  if (response.status() !== 201) throw new Error('Could not create agent ' + name + ': ' + await response.text());
  return await response.json() as AgentRecord;
}

async function createGroup(request: APIRequestContext, leadAgentId: string): Promise<GroupRecord> {
  const response = await request.post('/api/v1/task-groups', {
    headers,
    data: { lead_agent_id: leadAgentId, parent_group_id: null, title: 'A007 console group', goal: 'Exercise the owner console', priority: 3, budget_tokens: 20_000, deadline_ms: null }
  });
  expect(response.status()).toBe(201);
  const group = await response.json() as GroupRecord;
  if (group.state !== 'active') {
    const resumed = await request.post('/api/v1/task-groups/' + group.id + '/resume', { headers });
    expect(resumed.ok()).toBe(true);
  }
  return group;
}

async function expectNoAxe(page: Page, selector: string): Promise<void> {
  const results = await new AxeBuilder({ page }).include(selector).analyze();
  const violations = results.violations.flatMap(violation => violation.nodes.map(node => ({ id: violation.id, target: node.target, failure: node.failureSummary })));
  expect(violations, JSON.stringify(violations)).toEqual([]);
}

test('A007 owner console routes, privacy, safeguards, queue action and axe', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const botResponse = await request.post('/api/v1/bots', { headers, data: { name: 'A007 root' } });
  expect(botResponse.status()).toBe(201);
  const bot = await botResponse.json() as BotRecord;
  const roots = await (await request.get('/api/v1/agents')).json() as AgentNode[];
  const root = roots.find(agent => agent.bot_id === bot.id);
  expect(root).toBeDefined();
  const rootBudget = await request.patch('/api/v1/agents/' + root!.id, { headers, data: { slot_budget: 20, daily_token_budget: 200_000 } });
  expect(rootBudget.ok()).toBe(true);

  const lead = await createAgent(request, root!.id, 'A007 lead', 'lead', 2, 100_000);
  const mover = await createAgent(request, lead.id, 'A007 mover', 'subagent', 0);
  const fullParent = await createAgent(request, root!.id, 'A007 full destination', 'lead', 3);
  const paused = await createAgent(request, fullParent.id, 'A007 paused specialist', 'subagent', 0);
  const pause = await request.post('/api/v1/agents/' + paused.id + '/pause', { headers });
  expect(pause.ok()).toBe(true);
  for (const name of ['A007 occupant one', 'A007 occupant two', 'A007 occupant three']) {
    await createAgent(request, fullParent.id, name, 'subagent', 0);
  }

  const note = await request.post('/api/v1/agents/' + mover.id + '/notes', {
    headers,
    data: { author_agent_id: lead.id, body: 'A007 private subject note', tags: 'privacy' }
  });
  expect(note.status()).toBe(201);
  const ownerNotes = await (await request.get('/api/v1/agents/' + mover.id + '/notes?viewer_agent_id=' + encodeURIComponent(root!.id))).json() as Array<{ body: string }>;
  const subjectNotes = await (await request.get('/api/v1/agents/' + mover.id + '/notes?viewer_agent_id=' + encodeURIComponent(mover.id))).json() as Array<{ body: string }>;
  expect(ownerNotes.some(entry => entry.body === 'A007 private subject note')).toBe(true);
  expect(subjectNotes).toEqual([]);

  const group = await createGroup(request, lead.id);
  const blackboard = await request.post('/api/v1/task-groups/' + group.id + '/blackboard', {
    headers,
    data: { author_agent_id: lead.id, kind: 'finding', title: 'A007 evidence', body: 'Read-only board finding', tags: 'e2e' }
  });
  expect(blackboard.status()).toBe(201);
  const itemResponse = await request.post('/api/v1/task-groups/' + group.id + '/items', {
    headers,
    data: { title: 'A007 review candidate', goal: 'Exercise owner waiver', acceptance: 'Owner can waive a review row.', assignee_agent_id: mover.id, budget_tokens: 100 }
  });
  expect(itemResponse.status()).toBe(201);
  const item = await itemResponse.json() as TaskItem;
  for (const state of ['queued', 'running', 'review']) {
    const updated = await request.patch('/api/v1/task-items/' + item.id, { headers, data: { state } });
    expect(updated.ok(), await updated.text()).toBe(true);
  }

  await page.goto('/#/agents');
  await expect(page.getByRole('heading', { name: 'Agents', exact: true, level: 1 })).toBeVisible();
  // The hierarchy lives under the Agents tab of the console.
  await page.getByRole('tab', { name: 'Agents' }).click();
  await expect(page.locator('#agents-panel-agents').getByRole('link', { name: 'A007 mover', exact: true })).toBeVisible();
  await expect(page.getByText('3 used of 3 · 0 available')).toBeVisible();
  await expectNoAxe(page, '.agents-page');
  await page.screenshot({ path: resolve(evidence, 'agents-tree.png'), fullPage: true });

  const leadLink = page.locator('#agents-panel-agents').getByRole('link', { name: 'A007 lead', exact: true });
  await leadLink.focus();
  await expect(leadLink).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(origin + '/#/agents/' + lead.id);
  await expect(page.getByRole('heading', { name: 'A007 lead', exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Repurpose agent', exact: true })).toBeVisible();
  await expect(page.getByLabel('Supersede with')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Move agent', exact: true })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Messages and reports' })).toBeVisible();
  await expect(page.getByRole('status').filter({ hasText: 'Agent messages are not available yet.' })).toHaveCount(0);
  await expectNoAxe(page, '.agents-page');
  await page.screenshot({ path: resolve(evidence, 'agents-detail.png'), fullPage: true });

  await page.getByRole('button', { name: 'Move agent', exact: true }).click();
  await expect(page.getByRole('option', { name: /A007 mover.*own subtree/ })).toBeDisabled();
  await expect(page.getByRole('option', { name: /A007 full destination.*no capacity/ })).toBeDisabled();
  await expect(page.getByRole('button', { name: 'Confirm move' })).toBeDisabled();
  await page.getByRole('button', { name: 'Cancel', exact: true }).click();

  await page.goto('/#/agents/' + paused.id);
  await expect(page.getByRole('heading', { name: 'A007 paused specialist', exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Resume agent', exact: true })).toBeDisabled();
  await expect(page.getByRole('note')).toContainText('Activation is blocked: A007 full destination has only 0 free slot');
  await expect(page.getByText('A007 private subject note')).toHaveCount(0);

  await page.goto('/#/agents/' + mover.id);
  await expect(page.getByRole('heading', { name: 'A007 mover', exact: true })).toBeVisible();
  await expect(page.getByText('A007 private subject note')).toBeVisible();

  await page.goto('/#/groups/' + group.id);
  await expect(page.getByRole('heading', { name: 'Group board', exact: true })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'A007 console group', exact: true })).toBeVisible();
  await expect(page.getByText('0 spent of 20000 tokens', { exact: true })).toBeVisible();
  const reviewItem = page.locator('.group-items article').filter({ hasText: 'A007 review candidate' });
  await expect(reviewItem).toBeVisible();
  await expect(reviewItem.getByText('review', { exact: true })).toBeVisible();
  await expect(reviewItem.getByText('unverified', { exact: true })).toBeVisible();
  await expect(reviewItem.getByText('0 spent of 100 tokens', { exact: true })).toBeVisible();
  await expect(page.getByText('Read-only board finding')).toBeVisible();
  await expect(page.locator('.blackboard-panel button')).toHaveCount(0);
  await page.getByLabel('Kind').selectOption('finding');
  await expect(page.getByText('Read-only board finding')).toBeVisible();
  await expectNoAxe(page, '.group-board');
  await page.screenshot({ path: resolve(evidence, 'agents-group-board.png'), fullPage: true });

  const questionRequests: string[] = [];
  const answerRequests: { url: string; body: string }[] = [];
  page.on('request', browserRequest => {
    const pathname = new URL(browserRequest.url()).pathname;
    if (pathname.startsWith('/api/v1/questions/')) questionRequests.push(pathname);
    if (/\/api\/v1\/agents\/[^/]+\/questions\/[^/]+\/answer$/.test(pathname)) {
      answerRequests.push({ url: pathname, body: browserRequest.postData() ?? '' });
    }
  });
  await page.route(/\/api\/v1\/owner-queue\?root_agent_id=/, async route => {
    const response = await route.fetch();
    if (!response.ok()) { await route.fulfill({ response }); return; }
    const rows = await response.json() as QueueRow[];
    const rootQuestion: QueueRow = {
      id: 'a007-message-row', kind: 'root_question', group_id: group.id, group_title: 'A007 console group',
      item_id: null, agent_id: root!.id, reason: 'A007 root question fixture (root answer path proof).', created_at_ms: Date.now()
    };
    await route.fulfill({ response, body: JSON.stringify([...rows, rootQuestion]) });
  });
  await page.goto('/#/queue');
  await expect(page.getByRole('heading', { name: 'Owner queue', exact: true })).toBeVisible();
  await expect(page.getByText('Awaiting verification.')).toBeVisible();
  await expect(page.getByText('A007 root question fixture (root answer path proof).')).toBeVisible();
  await expect(page.getByLabel('Your answer')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Answer root question' })).toBeVisible();
  expect(questionRequests).toEqual([]);
  await expectNoAxe(page, '.owner-queue-page');
  await page.screenshot({ path: resolve(evidence, 'agents-owner-queue.png'), fullPage: true });

  // The row is synthetic, so the server refuses it; what matters is that the
  // console posts the owner's answer to the root-question route and never to the
  // structured question API.
  await page.getByLabel('Your answer').fill('Ship the console');
  await page.getByRole('button', { name: 'Answer root question' }).click();
  await expect.poll(() => answerRequests.length).toBeGreaterThan(0);
  expect(answerRequests[0].url).toBe('/api/v1/agents/' + root!.id + '/questions/a007-message-row/answer');
  expect(JSON.parse(answerRequests[0].body)).toEqual({ answer: 'Ship the console' });
  expect(questionRequests).toEqual([]);

  // Work reviews link to the matching Work items row; waiving happens there,
  // not in a second set of queue actions.
  const workItemsLink = page.getByRole('link', { name: 'Open in Work items', exact: true });
  await expect(workItemsLink).toHaveAttribute('href', '#/tasks?group=' + group.id + '&state=review&item=' + item.id);
  await workItemsLink.click();
  await expect(page).toHaveURL(origin + '/#/tasks?group=' + group.id + '&state=review&item=' + item.id);
  await expect(page.getByRole('heading', { name: 'Work items', exact: true })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'A007 review candidate', exact: true })).toBeVisible();
  const waiveResponse = page.waitForResponse(response => response.request().method() === 'POST'
    && response.url().endsWith('/api/v1/task-items/' + item.id + '/waive'));
  await page.getByRole('button', { name: 'Waive verification', exact: true }).click();
  expect((await waiveResponse).ok()).toBe(true);
  await expect.poll(async () => {
    const detail = await (await request.get('/api/v1/task-groups/' + group.id)).json() as { items: TaskItem[] };
    return detail.items.find(entry => entry.id === item.id);
  }).toMatchObject({ state: 'done', waived_by_owner: true });
  await page.goto('/#/queue');
  await expect(page.getByText('Awaiting verification.')).toHaveCount(0);
  expect(questionRequests).toEqual([]);
});
