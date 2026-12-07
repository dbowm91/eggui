import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { mockProviderOrigin, mockProviderUrl } from './test-config';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };

// Integration M019: the fixture holds the deep fanout's perspective search
// open for a query carrying this marker, so the stop lands while the
// searches are in flight rather than after the run has finished.
const HOLD_MARKER = 'm019 deep fanout hold fixture';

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


async function runEventText(request: APIRequestContext, runId: string) {
  const response = await request.get('/api/v1/runs/' + runId + '/events?after=0');
  expect(response.ok()).toBe(true);
  return await response.text();
}

// The fanout is in flight once the fixture has received the marked query.
async function waitForFanout(request: APIRequestContext, deadline: number) {
  while (Date.now() < deadline) {
    const response = await request.get(mockProviderOrigin + '/__test/research-queries');
    expect(response.ok()).toBe(true);
    const queries = await response.json() as string[];
    if (queries.some(query => query.includes(HOLD_MARKER))) return queries;
    await new Promise(resolve => setTimeout(resolve, 100));
  }
  return [] as string[];
}

async function researchQueryCount(request: APIRequestContext) {
  const response = await request.get(mockProviderOrigin + '/__test/research-queries');
  expect(response.ok()).toBe(true);
  const queries = await response.json() as string[];
  return queries.filter(query => query.includes(HOLD_MARKER)).length;
}

// The fixture counts a search the server dropped mid-flight.
async function waitForDroppedSearch(request: APIRequestContext, deadline: number) {
  while (Date.now() < deadline) {
    const response = await request.get(mockProviderOrigin + '/__test/state');
    expect(response.ok()).toBe(true);
    const state = await response.json() as { cancellations: number };
    if (state.cancellations > 0) return state.cancellations;
    await new Promise(resolve => setTimeout(resolve, 100));
  }
  return 0;
}

// The run settles in its own time; the acceptance item is ten seconds.
async function waitForRunStatus(
  request: APIRequestContext,
  conversationId: string,
  status: string,
  deadline: number
) {
  let seen = 'none';
  while (Date.now() < deadline) {
    const response = await request.get('/api/v1/conversations/' + conversationId + '/latest-run');
    if (response.ok()) {
      const run = await response.json() as { id: string; status: string };
      seen = run.status;
      if (run.status === status) return run;
    }
    await new Promise(resolve => setTimeout(resolve, 100));
  }
  throw new Error('The run did not settle as ' + status + '; the last status was ' + seen);
}

test('a stop during the deep perspective fanout settles the run cancelled without a fallback', async ({ page, request }) => {
  test.setTimeout(120_000);
  await request.post(mockProviderOrigin + '/__test/reset');
  const connection = await createConnection(request, 'M019 deep stop ' + Date.now());
  let conversationId = '';
  try {
    await page.goto('/');
    conversationId = await newChat(page);
    await chooseModel(page, connection.name, 'deep-hold-fanout-model');
    await page.locator('#message-draft').fill('@deepresearch Hold the fanout for the M019 stop test');
    await page.getByRole('button', { name: 'Send message' }).click();

    // The run is searching when the fixture has received the marked query.
    const fanoutQueries = await waitForFanout(request, Date.now() + 30_000);
    expect(fanoutQueries.length).toBeGreaterThan(0);

    await expect(page.getByRole('button', { name: 'Stop response' })).toBeVisible({ timeout: 15_000 });
    const stoppedAt = Date.now();
    await page.getByRole('button', { name: 'Stop response' }).click();

    // The run settles cancelled within ten seconds of the click.
    const settled = await waitForRunStatus(request, conversationId, 'cancelled', stoppedAt + 10_000);
    expect(Date.now() - stoppedAt).toBeLessThan(10_000);

    // The in-flight perspective search was dropped, not waited out: the
    // fixture holds it for eight seconds, so only a dropped call can end
    // the fanout early.
    expect(await waitForDroppedSearch(request, stoppedAt + 10_000)).toBeGreaterThan(0);

    // The stopped fanout opened no further search.
    const queriesAfterDrop = await researchQueryCount(request);
    await page.waitForTimeout(1_000);
    expect(await researchQueryCount(request)).toBe(queriesAfterDrop);

    // The run's log names no fallback and no lost retrieval.
    const text = await runEventText(request, settled.id);
    expect(text).not.toContain('single-search fallback');
    expect(text).not.toContain('no sources survived discovery');
    expect(text).not.toContain('continuing with partial evidence');
    expect(text).not.toContain('planner failed');

    // The owner sees the stop.
    await expect(page.locator('p.sr-only[role="status"]')).toContainText('Response stopped.', { timeout: 15_000 });
  } finally {
    if (conversationId) await request.delete('/api/v1/conversations/' + conversationId, { headers: { Origin: origin } });
    await request.delete('/api/v1/connections/' + connection.id, { headers: { Origin: origin } });
  }
});