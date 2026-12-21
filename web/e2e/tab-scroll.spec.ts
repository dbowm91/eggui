import { readFileSync } from 'node:fs';
import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { mockProviderUrl } from './test-config';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/agents/001/screenshots');
const fixtures = resolve(process.cwd(), 'e2e/fixtures/attachments');
const run = `${Date.now().toString(36)}${Math.random().toString(16).slice(2, 6)}`;

type BotRecord = { id: string };
type AgentRecord = { id: string; bot_id: string | null; name: string };
type AgentNode = AgentRecord & { children: AgentNode[] };

test.describe.configure({ timeout: 180_000 });

/**
 * A tab page owns its scrolling: the page box is bounded by the window, the
 * content inside it is taller than the box, and the box scrolls. The window
 * itself must not scroll, or the header would disappear with the page.
 */
async function scrollProof(page: Page, selector: string, label: string): Promise<void> {
  const container = page.locator(selector);
  await expect(container, label + ' must be on screen').toBeVisible();
  const metrics = await container.evaluate(element => ({
    overflowY: getComputedStyle(element).overflowY,
    scrollHeight: element.scrollHeight,
    clientHeight: element.clientHeight
  }));
  expect(metrics.overflowY, label + ' must own its scrolling').toBe('auto');
  expect(metrics.scrollHeight, label + ' must hold more content than the box').toBeGreaterThan(metrics.clientHeight);
  const scrolled = await container.evaluate(element => {
    element.scrollTop = element.scrollHeight;
    return element.scrollTop;
  });
  expect(scrolled, label + ' must scroll').toBeGreaterThan(0);
  const windowScrolls = await page.evaluate(() => document.documentElement.scrollHeight > window.innerHeight + 1);
  expect(windowScrolls, 'the window itself must not scroll').toBe(false);
}

async function reset(request: APIRequestContext): Promise<void> {
  const bots = await (await request.get('/api/v1/bots')).json() as BotRecord[];
  for (const bot of bots) await request.delete('/api/v1/bots/' + bot.id, { headers: { Origin: origin } });
  const conversations = await (await request.get('/api/v1/conversations?include_archived=true&limit=200&offset=0')).json() as Array<{ id: string }>;
  for (const conversation of conversations) await request.delete('/api/v1/conversations/' + conversation.id, { headers: { Origin: origin } });
  // Scheduled tasks are durable and capped at ten, so the earlier runs have
  // to be cleared before this spec seeds its own.
  const tasks = await (await request.get('/api/v1/scheduled-tasks')).json() as Array<{ id: string }>;
  for (const task of tasks) await request.delete('/api/v1/scheduled-tasks/' + task.id, { headers: { Origin: origin } });
}

async function seedAgents(request: APIRequestContext): Promise<AgentRecord> {
  const created = await request.post('/api/v1/bots', { headers, data: { name: 'Scroll root' } });
  expect(created.status()).toBe(201);
  const bot = await created.json() as BotRecord;
  const roots = await (await request.get('/api/v1/agents')).json() as AgentNode[];
  const root = roots.find(agent => agent.bot_id === bot.id)!;
  await request.patch('/api/v1/agents/' + root.id, { headers, data: { slot_budget: 30, daily_token_budget: 5_000_000 } });
  for (const name of ['Scroll lead one', 'Scroll lead two', 'Scroll lead three']) {
    const agent = await request.post('/api/v1/agents', {
      headers,
      data: { parent_agent_id: root.id, kind: 'lead', lifetime: 'persistent', name, slot_budget: 1, daily_token_budget: 50_000 }
    });
    expect(agent.status()).toBe(201);
  }
  return root;
}

async function seedOwnerQueue(request: APIRequestContext, root: AgentRecord): Promise<void> {
  const lead = await request.post('/api/v1/agents', {
    headers,
    data: { parent_agent_id: root.id, kind: 'lead', lifetime: 'persistent', name: 'Scroll queue lead', slot_budget: 2, daily_token_budget: 50_000 }
  });
  expect(lead.status()).toBe(201);
  const leadAgent = await lead.json() as AgentRecord;
  const group = await request.post('/api/v1/task-groups', {
    headers,
    data: { lead_agent_id: leadAgent.id, parent_group_id: null, title: 'Scroll queue group', goal: 'Fill the owner queue', priority: 3, budget_tokens: 50_000, deadline_ms: null }
  });
  expect(group.status()).toBe(201);
  const taskGroup = await group.json() as { id: string; state: string };
  if (taskGroup.state !== 'active') {
    await request.post('/api/v1/task-groups/' + taskGroup.id + '/resume', { headers });
  }
  for (let index = 0; index < 5; index += 1) {
    const item = await request.post('/api/v1/task-groups/' + taskGroup.id + '/items', {
      headers,
      data: { title: 'Scroll review item ' + index, goal: 'Fill the owner queue', acceptance: 'The owner can review it.', assignee_agent_id: leadAgent.id, budget_tokens: 100 }
    });
    expect(item.status()).toBe(201);
    const taskItem = await item.json() as { id: string };
    for (const state of ['queued', 'running', 'review']) {
      const updated = await request.patch('/api/v1/task-items/' + taskItem.id, { headers, data: { state } });
      expect(updated.ok(), await updated.text()).toBe(true);
    }
  }
}

async function seedScheduledTasks(request: APIRequestContext): Promise<void> {
  const settings = await request.patch('/api/v1/settings', {
    headers,
    data: { scheduled_tasks_enabled: true, scheduled_task_model_creation: true, task_notifications_enabled: true, timezone: 'UTC' }
  });
  expect(settings.ok()).toBe(true);
  const connection = await request.post('/api/v1/connections', {
    headers,
    data: { name: 'Scroll mock ' + run, base_url: mockProviderUrl }
  });
  expect(connection.status()).toBe(201);
  const model = await connection.json() as { id: string };
  for (let index = 0; index < 4; index += 1) {
    const created = await request.post('/api/v1/scheduled-tasks', {
      headers,
      data: {
        title: 'Scroll task ' + index,
        instructions: 'Report the scroll container height.',
        schedule_kind: 'once',
        once_at_ms: Date.now() + 3_600_000,
        timezone: 'UTC',
        model_connection_id: model.id,
        model_id: 'task-model'
      }
    });
    expect(created.status(), await created.text()).toBe(201);
  }
}

test('the agents, owner queue, library and scheduled tabs scroll inside their own page', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  await reset(request);
  const root = await seedAgents(request);
  await seedOwnerQueue(request, root);
  await seedScheduledTasks(request);

  await page.setViewportSize({ width: 1280, height: 430 });

  await page.goto('/#/agents');
  await expect(page.getByRole('heading', { name: 'Agents', exact: true, level: 1 })).toBeVisible();
  // The hierarchy lives under the Agents tab of the console.
  await page.getByRole('tab', { name: 'Agents' }).click();
  // The tree arrives after the page does; measuring before it lands would
  // measure the empty state instead of the page.
  await expect(page.getByRole('link', { name: 'Scroll lead one' })).toBeVisible();
  await scrollProof(page, '.agents-page', 'the agents tab');
  await page.screenshot({ path: resolve(evidence, '03-agents-tab-scroll.png') });

  await page.goto('/#/queue');
  await expect(page.getByRole('heading', { name: 'Owner queue' })).toBeVisible();
  // A review row shows its group title and the reason the owner is asked.
  await expect(page.getByText('Scroll queue group').first()).toBeVisible({ timeout: 30_000 });
  await expect(page.getByText('Awaiting verification.').first()).toBeVisible({ timeout: 30_000 });
  await scrollProof(page, '.owner-queue-page', 'the owner queue tab');
  await page.screenshot({ path: resolve(evidence, '04-owner-queue-scroll.png') });

  await page.goto('/#/library');
  await expect(page.getByRole('heading', { name: 'Library', exact: true })).toBeVisible();
  await page.getByLabel('Upload to Library').setInputFiles([
    { name: `scroll-note-${run}.md`, mimeType: 'text/markdown', buffer: readFileSync(resolve(fixtures, 'notes.md')) },
    { name: `scroll-rows-${run}.csv`, mimeType: 'text/csv', buffer: readFileSync(resolve(fixtures, 'rows.csv')) },
    { name: `scroll-other-${run}.md`, mimeType: 'text/markdown', buffer: readFileSync(resolve(fixtures, 'notes.md')) }
  ]);
  await expect(page.locator('.library-card', { hasText: `scroll-note-${run}.md` })).toBeVisible({ timeout: 60_000 });
  await expect(page.locator('.library-card', { hasText: `scroll-other-${run}.md` })).toBeVisible({ timeout: 60_000 });
  await scrollProof(page, '.library-scroll', 'the library tab');
  await page.screenshot({ path: resolve(evidence, '05-library-scroll.png') });

  await page.goto('/#/scheduled');
  await expect(page.getByRole('heading', { name: 'Scheduled', exact: true })).toBeVisible();
  await expect(page.locator('.scheduled-row')).toHaveCount(4, { timeout: 30_000 });
  await scrollProof(page, '.scheduled-page', 'the scheduled tab');
  await page.screenshot({ path: resolve(evidence, '06-scheduled-scroll.png') });

  await page.setViewportSize({ width: 1280, height: 900 });
});
