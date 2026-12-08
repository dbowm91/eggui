import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { mockProviderUrl, toolResults } from './test-config';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const mockRoot = mockProviderUrl.replace(/\/v1$/, '');
const headers = { Origin: origin, 'Content-Type': 'application/json' };

// Coding M009: the workspace tools are available only for a conversation that
// owns a workspace, and their activity rows carry the `workspace` phase. The six
// catalog entries share one provider-facing `workspace` wire, so that is the name
// a round advertises and a discovery loads. The browser gate covers
// list/write/read/search. `exec` needs a real VM, so it is covered by the
// supervisor's fixture tests and the live latency measurement rather than by this
// gate.
test.describe.configure({ timeout: 150_000 });

async function waitForShell(page: Page) {
  await expect(page.getByRole('region', { name: 'Chat workspace' })).toBeVisible({ timeout: 30_000 });
}

async function createConnection(request: APIRequestContext) {
  const created = await request.post('/api/v1/connections', {
    headers,
    data: {
      name: `M009 mock ${Date.now()}-${Math.random().toString(16).slice(2, 8)}`,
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

async function createWorkspace(request: APIRequestContext, conversationId: string) {
  const created = await request.post('/api/v1/coding/workspaces', {
    headers,
    data: { title: 'M009 workspace tools', conversation_id: conversationId }
  });
  expect(created.status()).toBe(201);
  return await created.json() as { id: string; title: string };
}

async function deleteWorkspace(request: APIRequestContext, id: string) {
  await request.delete(`/api/v1/coding/workspaces/${id}`, { headers: { Origin: origin } });
}

async function send(page: Page, text: string) {
  await page.locator('#message-draft').fill(text);
  await page.getByRole('button', { name: 'Send message' }).click();
}

test('workspace tools run inside a workspace and render the workspace phase', async ({ page, request }) => {
  await request.post(`${mockRoot}/__test/reset`);
  const connection = await createConnection(request);
  await page.goto('/');
  await waitForShell(page);
  const conversationId = await newChat(page);
  await chooseModel(page, connection.name, 'workspace-tool-model');

  // A workspace must exist before the run starts: the tool list is decided at
  // dispatch and the file tools never allocate one.
  const workspace = await createWorkspace(request, conversationId);

  try {
    await send(page, 'Write notes/todo.md, read it back, search for hello and list the folder.');

    const answer = page.locator('.message--assistant').last();
    await expect(answer).toContainText('Workspace tools are available.', { timeout: 60_000 });
    await expect(answer).toContainText('hello from the workspace');

    // Four workspace steps, each in the existing work disclosure.
    const panel = answer.locator('.work-panel').first();
    if (!(await panel.getAttribute('open'))) {
      await panel.locator('summary').click();
    }
    await expect(panel.locator('.work-events li.is-workspace').first()).toBeVisible();
    await expect(panel).toContainText('write notes/todo.md');
    await expect(panel).toContainText('read notes/todo.md');
    await expect(panel).toContainText('search hello');
    await expect(panel).toContainText('list notes');
    // A workspace label never carries a host path.
    await expect(panel).not.toContainText('coding/workspaces');

    // The write is real: the workspace manager lists the file.
    const files = await (await request.get(
      `/api/v1/coding/workspaces/${workspace.id}/files?path=notes`
    )).json() as { entries?: Array<{ name: string; kind: string }> };
    expect(files.entries?.some(entry => entry.name === 'todo.md' && entry.kind === 'file')).toBe(true);

    // Every advertised function was present and every result is untrusted JSON
    // with a workspace-relative path.
    const body = await (await request.get(`${mockRoot}/__test/last-request`)).json() as {
      tools?: Array<{ function?: { name?: string } }>;
      messages: Array<{ role: string; content?: unknown }>;
    };
    const names = (body.tools ?? []).map(tool => String(tool.function?.name ?? ''));
    // Tools M007: the merged wire is what the round carries, by discovery.
    expect(names).toContain('workspace');
    const results = toolResults(body.messages)
      .map(message => JSON.parse(String(message.content)) as Record<string, unknown>);
    expect(results).toHaveLength(4);
    for (const result of results) {
      expect(result.untrusted).toBe(true);
      expect(String(result.tool)).toMatch(/^workspace_/);
    }
    expect(results[0].tool).toBe('workspace_write');
    expect(results[0].path).toBe('notes/todo.md');
    expect(results[0].created).toBe(true);
    expect(results[1].tool).toBe('workspace_read');
    expect(results[1].content).toBe('hello from the workspace\n');
    expect(results[1].sha256).toMatch(/^[0-9a-f]{64}$/);
    expect(results[2].tool).toBe('workspace_search');
    expect((results[2].matches as Array<Record<string, unknown>>)[0]).toMatchObject({
      path: 'notes/todo.md',
      line: 1
    });
    expect(results[3].tool).toBe('workspace_list');
    expect((results[3].entries as Array<Record<string, unknown>>)[0]).toMatchObject({
      name: 'todo.md',
      kind: 'file'
    });
    const serialized = JSON.stringify(results);
    expect(serialized).not.toContain(workspace.id);
    expect(serialized).not.toContain('coding/workspaces');
  } finally {
    await deleteWorkspace(request, workspace.id);
  }
});

test('workspace tools are absent without a workspace and the model says so', async ({ page, request }) => {
  await request.post(`${mockRoot}/__test/reset`);
  const connection = await createConnection(request);
  await page.goto('/');
  await waitForShell(page);
  await newChat(page);
  await chooseModel(page, connection.name, 'workspace-tool-model');

  await send(page, 'List the workspace.');
  const answer = page.locator('.message--assistant').last();
  await expect(answer).toContainText('Workspace tools are unavailable.', { timeout: 60_000 });

  const body = await (await request.get(`${mockRoot}/__test/last-request`)).json() as {
    tools?: Array<{ function?: { name?: string } }>;
  };
  const names = (body.tools ?? []).map(tool => String(tool.function?.name ?? ''));
  expect(names).not.toContain('workspace');
});
