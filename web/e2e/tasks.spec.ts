import AxeBuilder from '@axe-core/playwright';
import { expect, test, type APIRequestContext } from '@playwright/test';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };

type BotRecord = { id: string };
type AgentNode = { id: string; bot_id: string | null };
type GroupRecord = { id: string; state: string };
type ItemRecord = { id: string; title: string; state: string };

async function reset(request: APIRequestContext): Promise<void> {
  const bots = await (await request.get('/api/v1/bots')).json() as BotRecord[];
  for (const bot of bots) {
    await request.delete('/api/v1/bots/' + bot.id, { headers: { Origin: origin } });
  }
}

// A014: the owner task queue. One group with one item is enough to prove the
// read model, the detail drawer and the accessibility gate at every
// viewport the project list runs.
test('the owner task queue lists a work item and opens its detail', async ({ page, request }) => {
  await reset(request);
  const botResponse = await request.post('/api/v1/bots', { headers, data: { name: 'A014 root' } });
  expect(botResponse.status()).toBe(201);
  const bot = await botResponse.json() as BotRecord;
  const roots = await (await request.get('/api/v1/agents')).json() as AgentNode[];
  const root = roots.find(agent => agent.bot_id === bot.id);
  expect(root).toBeTruthy();

  const leadResponse = await request.post('/api/v1/agents', {
    headers,
    data: {
      parent_agent_id: root!.id,
      kind: 'lead',
      lifetime: 'persistent',
      name: 'A014 lead',
      slot_budget: 2,
      // The lead must be able to fund the group below: a group's budget may
      // not exceed its lead agent's daily token budget.
      daily_token_budget: 20_000
    }
  });
  expect(leadResponse.status()).toBe(201);
  const lead = await leadResponse.json() as AgentNode;

  const groupResponse = await request.post('/api/v1/task-groups', {
    headers,
    data: {
      lead_agent_id: lead.id,
      parent_group_id: null,
      title: 'A014 queue group',
      goal: 'Exercise the owner task queue',
      priority: 3,
      budget_tokens: 20_000,
      deadline_ms: null
    }
  });
  expect(groupResponse.status()).toBe(201);
  const group = await groupResponse.json() as GroupRecord;
  if (group.state !== 'active') {
    const resumed = await request.post('/api/v1/task-groups/' + group.id + '/resume', { headers });
    expect(resumed.ok()).toBe(true);
  }

  const itemResponse = await request.post('/api/v1/task-groups/' + group.id + '/items', {
    headers,
    data: { title: 'A014 queued work item', goal: 'Prove the queue', acceptance: 'The row renders', budget_tokens: 1_000 }
  });
  expect(itemResponse.status()).toBe(201);
  const item = await itemResponse.json() as ItemRecord;

  await page.goto(origin + '/#/agents');
  await expect(page.getByRole('heading', { name: 'Owner queue' })).toBeVisible();
  await expect(page.getByRole('link', { name: 'Open owner queue' })).toHaveAttribute('href', '#/queue');
  const allWorkItems = page.getByRole('link', { name: 'View all work items' });
  await expect(allWorkItems).toHaveAttribute('href', '#/tasks');
  await allWorkItems.click();
  await expect(page).toHaveURL(origin + '/#/tasks');
  await expect(page.getByRole('heading', { name: 'Tasks' })).toBeVisible();
  await expect(page.getByText('A014 queued work item').first()).toBeVisible({ timeout: 15_000 });

  const listbox = page.getByRole('listbox', { name: 'Work items' });
  await listbox.focus();
  await listbox.press('ArrowDown');
  const activeOptionId = await listbox.getAttribute('aria-activedescendant');
  expect(activeOptionId).toBe('work-item-option-' + item.id);
  await expect(page.locator('#' + activeOptionId)).toHaveAttribute('aria-selected', 'true');
  await expect(page.getByRole('heading', { name: 'A014 queued work item' })).toBeVisible();

  const results = await new AxeBuilder({ page }).include('main').analyze();
  const violations = results.violations.flatMap(violation =>
    violation.nodes.map(node => ({ id: violation.id, target: node.target }))
  );
  expect(violations, JSON.stringify(violations)).toEqual([]);
});
