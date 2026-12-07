import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { mockProviderOrigin, mockProviderUrl, toolResults } from './test-config';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };

// The owner's own words reach the worker unchanged; the worker rewrites them
// into the keyword query the provider actually sees.
const OWNER_QUESTION_WEAK = 'Find the M018 worker weak fixture evidence, please?';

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
  await page.goto('/#/chat/' + conversation.id);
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

async function latestRun(request: APIRequestContext, conversationId: string) {
  const response = await request.get('/api/v1/conversations/' + conversationId + '/latest-run');
  expect(response.ok()).toBe(true);
  return await response.json() as { id: string; status: string };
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

test('a research worker whose search returns only weak cards returns the labelled weak fallback', async ({ page, request }) => {
  test.setTimeout(150_000);
  await request.post(mockProviderOrigin + '/__test/reset');
  const settings = await request.patch('/api/v1/settings', {
    headers,
    data: { web_search_enabled: true, web_search_degraded_fallback: true, web_search_max_tier: 'standard' }
  });
  expect(settings.ok()).toBe(true);
  const connection = await createConnection(request, 'M018 weak fallback ' + Date.now());
  let conversationId = '';
  try {
    await page.goto('/');
    conversationId = await newChat(page);
    await chooseModel(page, connection.name, 'research-worker-weak-model');
    await page.locator('#message-draft').fill(OWNER_QUESTION_WEAK);
    await page.getByRole('button', { name: 'Send message' }).click();
    await expect(page.getByText('Response complete.')).toBeVisible({ timeout: 120_000 });
    await expect(page.locator('.message--assistant').last()).toContainText('The available search evidence was weak');

    const latest = await latestRun(request, conversationId);
    expect(latest.status).toBe('completed');
    const { events } = await runEvents(request, latest.id);

    // The work trace names the ceiling it hit and the labels behind it, and
    // the assessor outage is a warning rather than an error.
    const labels = events
      .filter(item => item.event.type === 'tool_activity')
      .map(item => item.event.label ?? '');
    expect(labels.join('\n')).toContain('3 weak sources; no strong card survived · labels: weak 8');
    expect(labels.join('\n')).toContain('Assessor fallback · using filtered sources');
    expect(events.filter(item => item.event.type === 'tool_activity' && item.event.phase === 'error')).toHaveLength(0);

    // The bundle carries the fallback: three weak cards, the gap that says
    // no strong card survived, and an honest coverage row.
    const lastRequest = await (await request.get(mockProviderOrigin + '/__test/last-request')).json() as {
      messages: Array<{ role: string; content?: string }>;
    };
    const research = toolResults(lastRequest.messages)
      .map(message => String(message.content ?? ''))
      .find(text => text.includes('Research bundle')) ?? '';
    expect(research).toContain('[source:src_m018_weak_1]');
    expect(research).toContain('[source:src_m018_weak_3]');
    expect(research).not.toContain('src_m018_weak_4');
    expect(research).toContain('3 weak sources; no strong card survived.');
    expect(research).toContain('Coverage: overall=missing');
  } finally {
    if (conversationId) await request.delete('/api/v1/conversations/' + conversationId, { headers: { Origin: origin } });
    await request.delete('/api/v1/connections/' + connection.id, { headers: { Origin: origin } });
  }
});
