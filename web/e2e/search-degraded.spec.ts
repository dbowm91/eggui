import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { mockProviderOrigin, mockProviderUrl, toolResults } from './test-config';
import { gotoSettings } from './settings-nav';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/autonomy/001/screenshots');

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
  // The client binds the conversation only after it has applied the route.
  // A message sent before that lands on a conversation the client makes for
  // itself, so wait for the header that marks the route as applied.
  await expect(page.locator('.chat-header')).toBeVisible({ timeout: 30_000 });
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

test('Settings exposes Eggsearch health and persists the recovery controls', async ({ page, request }) => {
  const statusResponse = await request.get('/api/v1/integrations/eggsearch');
  expect(statusResponse.ok()).toBe(true);
  const status = await statusResponse.json() as {
    enabled: boolean;
    readiness: string;
    last_probe_ms: number | null;
    providers: Array<{ id: string; status: string; consecutive_failures: number; recent_failure_message: string | null }>;
  };
  expect(status.enabled).toBe(true);
  expect(status.readiness).toBe('ready');
  expect(status.last_probe_ms).toEqual(expect.any(Number));
  expect(status.providers).toContainEqual(expect.objectContaining({ id: 'yahoo', status: 'degraded', consecutive_failures: 32 }));

  const initial = await (await request.get('/api/v1/settings')).json() as {
    web_search_degraded_fallback: boolean;
    web_search_allow_unlisted_fetch: boolean;
  };
  expect(initial).toMatchObject({ web_search_degraded_fallback: true, web_search_allow_unlisted_fetch: true });

  await gotoSettings(page, 'search');
  await expect(page.getByRole('heading', { name: 'Eggsearch health' })).toBeVisible();
  await expect(page.getByText('Readiness: ready')).toBeVisible();
  await expect(page.getByText(/Last probe:/)).toBeVisible();
  await expect(page.getByText('yahoo · degraded')).toBeVisible();
  await expect(page.getByText(/HTTP 500 from provider fixture/)).toBeVisible();
  await expect(page.getByText(/at most three blocklist-checked weak cards/)).toBeVisible();

  await mkdir(evidence, { recursive: true });
  await page.locator('#eggsearch-health-title').scrollIntoViewIfNeeded();
  await page.screenshot({ path: resolve(evidence, 'settings-search-health.png'), fullPage: true });

  const fallback = page.getByRole('checkbox', { name: 'Weak evidence fallback' });
  try {
    await fallback.uncheck();
    await expect(page.getByText('Weak evidence fallback disabled.')).toBeVisible();
    const off = await (await request.get('/api/v1/settings')).json() as {
      web_search_degraded_fallback: boolean;
    };
    expect(off).toMatchObject({ web_search_degraded_fallback: false });
  } finally {
    await request.patch('/api/v1/settings', {
      headers,
      data: { web_search_degraded_fallback: true }
    });
  }
});

test('weak-only search returns three labelled cards and an open fetch reads both URLs', async ({ page, request }) => {
  test.setTimeout(120_000);
  await request.post(mockProviderOrigin + '/__test/reset');
  const patched = await request.patch('/api/v1/settings', {
    headers,
    data: {
      web_search_enabled: true,
      web_search_degraded_fallback: true,
      web_search_max_tier: 'standard'
    }
  });
  expect(patched.ok()).toBe(true);
  const connection = await createConnection(request, 'A001 degraded search ' + Date.now());
  let conversationId = '';
  try {
    await page.goto('/');
    conversationId = await newChat(page);
    await chooseModel(page, connection.name, 'search-degraded-model');
    await page.locator('#message-draft').fill('Find evidence, qualify weak results, and recover from a search miss.');
    await page.getByRole('button', { name: 'Send message' }).click();
    await expect(page.getByText('Response complete.')).toBeVisible({ timeout: 60_000 });
    const answer = page.locator('.message--assistant').last();
    await expect(answer).toContainText('available search evidence was weak');
    await expect(answer).toContainText('answer is qualified');

    const lastRequest = await (await request.get(mockProviderOrigin + '/__test/last-request')).json() as {
      messages: Array<{ role: string; content?: string }>;
    };
    const toolMessages = toolResults(lastRequest.messages);
    expect(toolMessages).toHaveLength(2);
    const weakResults = toolMessages[0].content ?? '';
    expect(weakResults).toContain('degraded_evidence');
    expect(weakResults).toContain('Evidence is thin');
    expect(weakResults.match(/Label: weak/g) ?? []).toHaveLength(3);
    expect(weakResults).toContain('total=8');
    expect(weakResults).toContain('weak_fallback=3');
    expect(weakResults.match(/<<<UNTRUSTED SEARCH CARD id=/g) ?? []).toHaveLength(3);
    expect(weakResults.match(/<<<END UNTRUSTED SEARCH CARD>>>/g) ?? []).toHaveLength(3);

    const fetchResult = toolMessages[1].content ?? '';
    expect(fetchResult).toContain('https://unlisted.example.com/a001/recovery');
    expect(fetchResult).toContain('http://127.0.0.1:11320/private');
    expect(fetchResult).not.toContain('Only public HTTP(S) URLs can be fetched outside search results.');
    const batches = await (await request.get(mockProviderOrigin + '/__test/last-batch-fetch')).json() as Array<Array<{ url: string }>>;
    expect(batches.flat().map(item => item.url)).toEqual([
      'https://unlisted.example.com/a001/recovery',
      'http://127.0.0.1:11320/private'
    ]);

    const latest = await (await request.get('/api/v1/conversations/' + conversationId + '/latest-run')).json() as { id: string };
    const eventText = await (await request.get('/api/v1/runs/' + latest.id + '/events?after=0')).text();
    expect(eventText).toContain('search_degraded');
    const activityLabels = eventText
      .split('\n')
      .filter(line => line.startsWith('data: '))
      .map(line => JSON.parse(line.slice(6)) as { event: { type: string; label?: string } })
      .filter(item => item.event.type === 'tool_activity')
      .map(item => item.event.label ?? '');
    expect(activityLabels).toContain('unlisted.example.com');
    expect(activityLabels).toContain('127.0.0.1');
    expect(activityLabels.join('\n')).not.toContain('fetch (unlisted)');
  } finally {
    if (conversationId) await request.delete('/api/v1/conversations/' + conversationId, { headers: { Origin: origin } });
    await request.delete('/api/v1/connections/' + connection.id, { headers: { Origin: origin } });
  }
});

test('empty search reports no relevant evidence and provider health', async ({ page, request }) => {
  await request.post(mockProviderOrigin + '/__test/reset');
  const patched = await request.patch('/api/v1/settings', {
    headers,
    data: {
      web_search_enabled: true,
      web_search_degraded_fallback: true,
      web_search_max_tier: 'standard'
    }
  });
  expect(patched.ok()).toBe(true);
  const connection = await createConnection(request, 'A001 empty search ' + Date.now());
  let conversationId = '';
  try {
    await page.goto('/');
    conversationId = await newChat(page);
    await chooseModel(page, connection.name, 'search-empty-model');
    await page.locator('#message-draft').fill('Search for the A001 empty results fixture and tell me what is supported.');
    await page.getByRole('button', { name: 'Send message' }).click();
    await expect(page.getByText('Response complete.')).toBeVisible({ timeout: 60_000 });
    await expect(page.locator('.message--assistant').last()).toContainText('No relevant evidence');

    const lastRequest = await (await request.get(mockProviderOrigin + '/__test/last-request')).json() as {
      messages: Array<{ role: string; content?: string }>
    };
    const toolMessages = toolResults(lastRequest.messages);
    expect(toolMessages).toHaveLength(1);
    expect(toolMessages[0].content).toContain('no_relevant_evidence');
    expect(toolMessages[0].content).toContain('Filter: total=0 kept=0');
    expect(toolMessages[0].content).toContain('Provider health: yahoo degraded (32 consecutive failures)');
    expect(toolMessages[0].content).not.toContain('<<<UNTRUSTED SEARCH CARD');
  } finally {
    if (conversationId) await request.delete('/api/v1/conversations/' + conversationId, { headers: { Origin: origin } });
    await request.delete('/api/v1/connections/' + connection.id, { headers: { Origin: origin } });
  }
});
