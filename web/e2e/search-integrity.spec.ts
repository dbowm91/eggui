import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { mockProviderOrigin, mockProviderUrl } from './test-config';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };

// The owner's own words. The model hands them to the worker unchanged, the
// way the live run did, so the worker is the one that has to rewrite them
// into a query that can stand alone in front of the provider.
const OWNER_QUESTION_PRIOR = 'Find the M018 worker prior evidence fixture, please?';
const OWNER_QUESTION_FAILED = 'Find the M018 worker failed fixture, please?';

type RunEvent = {
  event: { type: string; code?: string; message?: string; label?: string; phase?: string };
};

async function createConnection(request: APIRequestContext, name: string) {
  const response = await request.post('/api/v1/connections', {
    headers,
    data: { name, base_url: mockProviderUrl }
  });
  expect(response.status()).toBe(201);
  return await response.json() as { id: string; name: string };
}

async function newChat(page: Page) {
  await page.locator('.sidebar-primary').getByRole('button', { name: 'New chat', exact: true }).click();
  await expect(page).toHaveURL(/#\/chat$/);
  const response = await page.context().request.post('/api/v1/conversations', { headers, data: {} });
  expect(response.status()).toBe(201);
  const conversation = await response.json() as { id: string };
  // The app applies a route change only after it has finished booting, and it
  // loads the conversation that route names. A message sent before that lands
  // on a conversation the app creates for itself, so wait for the boot and
  // for the load before the first message goes out.
  const loaded = page.waitForResponse(res =>
    res.request().method() === 'GET'
    && res.url().split('?')[0].endsWith('/api/v1/conversations/' + conversation.id),
    { timeout: 30_000 });
  await page.goto('/#/chat/' + conversation.id);
  await expect(page.locator('.app-shell')).toHaveAttribute('aria-busy', 'false', { timeout: 30_000 });
  await loaded;
  return conversation.id;
}

async function chooseModel(page: Page, connectionName: string, modelId: string) {
  await page.locator('.model-picker-trigger').click();
  const picker = page.locator('.model-picker-content');
  await expect(picker).toBeVisible();
  const connection = picker.locator('.model-picker-connections').getByRole('button', { name: connectionName, exact: true });
  if (await connection.count()) await connection.dispatchEvent('click');
  const option = picker.locator('.model-option').filter({ hasText: modelId }).first();
  await expect(option).toBeVisible({ timeout: 15_000 });
  await option.dispatchEvent('click');
  await expect(picker).toHaveCount(0);
}

// The latest-run route only names a run once the conversation's selected
// branch points at the branch the run was created on, so it can answer null
// for a moment after the answer is already on screen. Poll for the run.
async function latestRun(request: APIRequestContext, conversationId: string) {
  const deadline = Date.now() + 30_000;
  while (Date.now() < deadline) {
    const response = await request.get('/api/v1/conversations/' + conversationId + '/latest-run');
    expect(response.ok()).toBe(true);
    const body = await response.json() as { id: string; status: string } | null;
    if (body?.id) return body;
    await new Promise(resolve => setTimeout(resolve, 100));
  }
  throw new Error('The conversation never reported a run.');
}

async function runStatus(request: APIRequestContext, conversationId: string) {
  const response = await request.get('/api/v1/conversations/' + conversationId + '/latest-run');
  if (!response.ok()) return 'pending';
  const body = await response.json() as { status: string } | null;
  return body?.status ?? 'pending';
}

async function runEvents(request: APIRequestContext, runId: string) {
  const response = await request.get('/api/v1/runs/' + runId + '/events?after=0');
  expect(response.ok()).toBe(true);
  const text = await response.text();
  const events = text
    .split('\n')
    .filter(line => line.startsWith('data: '))
    .map(line => JSON.parse(line.slice(6)) as RunEvent);
  return { text, events };
}

test('a research worker that returns nothing does not fail a run that already holds evidence', async ({ page, request }) => {
  test.setTimeout(150_000);
  await request.post(mockProviderOrigin + '/__test/reset');
  const settings = await request.patch('/api/v1/settings', {
    headers,
    data: { web_search_enabled: true, web_search_degraded_fallback: true, web_search_max_tier: 'standard' }
  });
  expect(settings.ok()).toBe(true);
  const connection = await createConnection(request, 'M018 prior evidence ' + Date.now());
  let conversationId = '';
  try {
    await page.goto('/');
    conversationId = await newChat(page);
    await chooseModel(page, connection.name, 'research-worker-prior-evidence-model');
    await page.locator('#message-draft').fill(OWNER_QUESTION_PRIOR);
    await page.getByRole('button', { name: 'Send message' }).click();
    await expect(page.getByText('Response complete.')).toBeVisible({ timeout: 120_000 });
    await expect(page.locator('.message--assistant').last()).toContainText('The answer uses the evidence gathered earlier');

    const latest = await latestRun(request, conversationId);
    expect(latest.status).toBe('completed');
    const { events } = await runEvents(request, latest.id);
    const types = events.map(item => item.event.type);
    expect(types).toContain('completed');
    expect(types).not.toContain('failed');

    // The empty worker result is a visible gap, not a silent success.
    const warnings = events.filter(item =>
      item.event.type === 'tool_activity'
      && item.event.phase === 'warn'
      && (item.event.label ?? '').includes('The research workers returned no evidence'));
    expect(warnings.length).toBeGreaterThan(0);

    // The evidence the run already held stays linked to the run.
    const evidence = await (await request.get('/api/v1/conversations/' + conversationId + '/evidence')).json() as Array<{ id: string; conversation_id: string }>;
    expect(evidence.length).toBeGreaterThan(0);
    expect(evidence.every(item => item.conversation_id === conversationId)).toBe(true);

    // Every query the provider saw is keyword-shaped and stands alone: the
    // owner's sentence never reaches the provider.
    const queries = await (await request.get(mockProviderOrigin + '/__test/search-queries')).json() as string[];
    expect(queries.length).toBeGreaterThan(0);
    expect(queries).not.toContain(OWNER_QUESTION_PRIOR);
    for (const query of queries) {
      expect(query).not.toContain('?');
      expect(query.toLowerCase()).not.toContain('please');
      expect(query.split(/\s+/).filter(Boolean).length).toBeLessThanOrEqual(16);
    }
    expect(queries.some(query => query.toLowerCase().includes('m018 worker prior evidence fixture'))).toBe(true);
  } finally {
    if (conversationId) await request.delete('/api/v1/conversations/' + conversationId, { headers: { Origin: origin } });
    await request.delete('/api/v1/connections/' + connection.id, { headers: { Origin: origin } });
  }
});

test('a run that gathers no evidence at all fails and names both causes', async ({ page, request }) => {
  test.setTimeout(150_000);
  await request.post(mockProviderOrigin + '/__test/reset');
  const settings = await request.patch('/api/v1/settings', {
    headers,
    data: { web_search_enabled: true, web_search_degraded_fallback: true, web_search_max_tier: 'standard' }
  });
  expect(settings.ok()).toBe(true);
  const connection = await createConnection(request, 'M018 no evidence ' + Date.now());
  let conversationId = '';
  try {
    await page.goto('/');
    conversationId = await newChat(page);
    await chooseModel(page, connection.name, 'research-worker-failed-model');
    await page.locator('#message-draft').fill(OWNER_QUESTION_FAILED);
    await page.getByRole('button', { name: 'Send message' }).click();
    await expect.poll(async () => runStatus(request, conversationId), { timeout: 120_000 }).toBe('failed');

    const latest = await latestRun(request, conversationId);
    const { events } = await runEvents(request, latest.id);
    const failures = events.filter(item => item.event.type === 'failed');
    expect(failures.length).toBeGreaterThan(0);
    expect(failures.some(item =>
      item.event.code === 'search_provider_failed'
      && (item.event.message ?? '').includes('The research workers failed and produced no evidence')
      && (item.event.message ?? '').includes('no search provider returned a usable result'))).toBe(true);
  } finally {
    if (conversationId) await request.delete('/api/v1/conversations/' + conversationId, { headers: { Origin: origin } });
    await request.delete('/api/v1/connections/' + connection.id, { headers: { Origin: origin } });
  }
});
