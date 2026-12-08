import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { mockProviderUrl, toolResults } from './test-config';

// Integration M016/M017: Eggsearch 0.4.5 advertises nine canonical tools and
// 0.4.4 advertises ten legacy ones. The client resolves a capability set, so
// both surfaces stay usable, and the knowledge brief is a model tool that
// returns dated candidate developments as citable evidence.

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const mockRoot = mockProviderUrl.replace(/\/v1$/, '');
const headers = { Origin: origin, 'Content-Type': 'application/json' };

const TOOLS_0_4_5 = [
  'build_evidence_bundle',
  'fetch',
  'knowledge_brief',
  'provider_status',
  'repo_map',
  'repo_search',
  'research_search',
  'security_search',
  'web_search'
];

const TOOLS_0_4_4 = [
  'batch_fetch',
  'build_evidence_bundle',
  'provider_status',
  'repo_fetch',
  'repo_map',
  'repo_search',
  'research_search',
  'security_search',
  'web_fetch',
  'web_search'
];

test.describe.configure({ timeout: 150_000 });

async function createConnection(request: APIRequestContext) {
  const created = await request.post('/api/v1/connections', {
    headers,
    data: {
      name: `M016 mock ${Date.now()}-${Math.random().toString(16).slice(2, 8)}`,
      base_url: `${mockRoot}/v1`
    }
  });
  expect(created.status()).toBe(201);
  return await created.json() as { id: string; name: string };
}

async function chooseModel(page: Page, connectionName: string, modelId: string) {
  await page.locator('.model-picker-trigger').click();
  await expect(page.locator('.model-picker-content')).toBeVisible();
  const picker = page.locator('.model-picker-content');
  const connections = picker.locator('.model-picker-connections button');
  await expect(connections.first()).toBeVisible();
  const connection = connections.filter({ hasText: connectionName }).first();
  await (await connection.count() ? connection : connections.first()).dispatchEvent('click');
  const option = picker.locator('.model-option').filter({ hasText: modelId }).first();
  await expect(option).toBeVisible({ timeout: 20_000 });
  await option.dispatchEvent('click');
  await expect(picker).toHaveCount(0);
}

async function newChat(page: Page): Promise<string> {
  await page.locator('.sidebar-primary').getByRole('button', { name: 'New chat', exact: true }).click();
  await expect(page).toHaveURL(/#\/chat$/);
  const created = await page.context().request.post('/api/v1/conversations', { headers, data: {} });
  expect(created.status()).toBe(201);
  const conversation = await created.json() as { id: string };
  await page.goto(`/#/chat/${conversation.id}`);
  // The client binds the conversation only after it has applied the route.
  // A message sent before that lands on a conversation the client makes for
  // itself, so wait for the header that marks the route as applied.
  await expect(page.locator('.chat-header')).toBeVisible({ timeout: 30_000 });
  return conversation.id;
}

async function send(page: Page, text: string) {
  await page.locator('#message-draft').fill(text);
  await page.getByRole('button', { name: 'Send message' }).click();
  await expect(page.getByText('Response complete.')).toBeVisible({ timeout: 30_000 });
}

// The status route re-probes the local Eggsearch server, so it always reports
// the surface the fixture is presenting right now.
async function eggsearchStatus(request: APIRequestContext) {
  const response = await request.get('/api/v1/integrations/eggsearch', { headers });
  expect(response.status()).toBe(200);
  return await response.json() as {
    enabled: boolean;
    server_version: string | null;
    tools: string[];
    message: string;
  };
}

async function setSurface(request: APIRequestContext, surface: '0.4.4' | '0.4.5') {
  const response = await request.post(`${mockRoot}/__test/eggsearch-surface`, {
    headers: { 'Content-Type': 'application/json' },
    data: { surface }
  });
  expect(response.status()).toBe(200);
}

test('the 0.4.5 surface is ready and search and fetch work through the canonical names', async ({ page, request }) => {
  await request.post(`${mockRoot}/__test/reset`);
  await setSurface(request, '0.4.5');
  const status = await eggsearchStatus(request);
  expect(status.enabled).toBe(true);
  expect(status.server_version).toBe('0.4.5');
  expect([...status.tools].sort()).toEqual([...TOOLS_0_4_5].sort());

  const connection = await createConnection(request);
  await page.goto('/');
  const conversationId = await newChat(page);
  await chooseModel(page, connection.name, 'tool-loop-model');
  await send(page, 'What does Tokio do?');
  await expect(page.locator('.message-list')).toContainText('Tool loop complete.');
  await expect(page.locator('.message-list .citation[href="https://example.com/fixture"]').last()).toContainText('Fixture source');

  // Tools M007: the round carries the core set, so the tools this run used
  // reached the provider through `tool_search`.
  const advertised = await (await request.get(`${mockRoot}/__test/advertised-tools`)).json() as string[];
  expect(advertised).toContain('tool_search');
  expect(advertised).toContain('web_search');
  expect(advertised).toContain('fetch');

  await request.delete(`/api/v1/conversations/${conversationId}`, { headers });
});

test('the model calls the knowledge brief and cites a dated development', async ({ page, request }) => {
  await request.post(`${mockRoot}/__test/reset`);
  await setSurface(request, '0.4.5');
  await eggsearchStatus(request);
  const connection = await createConnection(request);
  await page.goto('/');
  const conversationId = await newChat(page);
  await chooseModel(page, connection.name, 'knowledge-brief-model');
  await send(page, 'What changed in rust async runtimes since my cutoff?');

  const messages = page.locator('.message-list');
  await expect(messages).toContainText('The knowledge brief returned:');
  await expect(messages).toContainText('date_basis=provider_timestamp');
  await expect(messages).toContainText('The fixture released a dated development after the cutoff.');
  // The delta is an ordinary source card, so the citation token renders as a
  // citation like any other evidence.
  await expect(messages.locator('.citation[href="https://example.com/fixture"]').last()).toBeVisible();
  // The activity row lives in the collapsed work panel, so it is attached
  // rather than visible.
  await expect(page.getByText(/What's new: deltas fixture topic/)).toBeAttached();

  const lastRequest = await (await request.get(`${mockRoot}/__test/last-request`)).json() as {
    messages: Array<{ role: string; content?: string }>;
  };
  const toolMessages = toolResults(lastRequest.messages);
  expect(toolMessages).toHaveLength(1);
  // The tool result carries the citable token itself.
  expect(toolMessages[0].content).toContain('[source:kdelta_fixture_1]');
  expect(toolMessages[0].content).toContain('date_basis=provider_timestamp');
  // The brief is discoverable, so it reached the provider by being loaded.
  const advertised = await (await request.get(`${mockRoot}/__test/advertised-tools`)).json() as string[];
  expect(advertised).toContain('knowledge_brief');

  await request.delete(`/api/v1/conversations/${conversationId}`, { headers });
});

test('an unresolved cutoff is a typed message and never "nothing new"', async ({ page, request }) => {
  await request.post(`${mockRoot}/__test/reset`);
  await setSurface(request, '0.4.5');
  await eggsearchStatus(request);
  const connection = await createConnection(request);
  await page.goto('/');
  const conversationId = await newChat(page);
  await chooseModel(page, connection.name, 'knowledge-brief-empty-model');
  await send(page, 'What changed in rust async runtimes since my cutoff?');

  const messages = page.locator('.message-list');
  await expect(messages).toContainText('knowledge_brief_no_cutoff');
  await expect(messages).not.toContainText('nothing new');

  await request.delete(`/api/v1/conversations/${conversationId}`, { headers });
});

test('the 0.4.4 surface stays ready and the legacy names still work', async ({ page, request }) => {
  try {
    await request.post(`${mockRoot}/__test/reset`);
    await setSurface(request, '0.4.4');
    const status = await eggsearchStatus(request);
    expect(status.enabled).toBe(true);
    expect(status.server_version).toBe('0.4.4');
    expect([...status.tools].sort()).toEqual([...TOOLS_0_4_4].sort());

    const connection = await createConnection(request);
    await page.goto('/');
    const conversationId = await newChat(page);
    await chooseModel(page, connection.name, 'tool-loop-model');
    await send(page, 'What does Tokio do?');
    await expect(page.locator('.message-list')).toContainText('Tool loop complete.');
    await expect(page.locator('.message-list .citation[href="https://example.com/fixture"]').last()).toContainText('Fixture source');

    // The 0.4.4 server has no knowledge brief, so the model never sees one.
    const advertised = await (await request.get(`${mockRoot}/__test/advertised-tools`)).json() as string[];
    expect(advertised).not.toContain('knowledge_brief');
    expect(advertised).toContain('web_search');

    await request.delete(`/api/v1/conversations/${conversationId}`, { headers });
  } finally {
    await setSurface(request, '0.4.5');
  }
});
