import { mkdirSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { mockProviderUrl, toolResults } from './test-config';
import { gotoSettings } from './settings-nav';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const mockRoot = mockProviderUrl.replace(/\/v1$/, '');
const mockOrigin = `${mockRoot}/v1`;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/attachments/004');
const fixtures = resolve(process.cwd(), 'e2e/fixtures/attachments');

const fileTools = ['list_attachments', 'search_attachments', 'read_attachment'];

type CapturedMessage = {
  role: string;
  content?: unknown;
  tool_call_id?: string;
};

type CapturedRequest = {
  messages: CapturedMessage[];
  tools?: Array<{ type?: string; function?: { name?: string } }>;
};

type ConversationDetail = {
  messages: Array<{ role: string; content_json: string }>;
};

function fixture(name: string) {
  return readFileSync(resolve(fixtures, name));
}

async function createConnection(request: APIRequestContext, name: string) {
  const created = await request.post('/api/v1/connections', {
    headers,
    data: { name, base_url: mockOrigin }
  });
  expect(created.status()).toBe(201);
  return await created.json() as { id: string; name: string };
}

async function openModelPicker(page: Page) {
  await page.locator('.model-picker-trigger').click();
  await expect(page.locator('.model-picker-content')).toBeVisible();
}

async function chooseModel(page: Page, connectionName: string, modelId: string) {
  await openModelPicker(page);
  const picker = page.locator('.model-picker-content');
  const connections = picker.locator('.model-picker-connections button');
  await expect(connections.first()).toBeVisible();
  const connection = connections.filter({ hasText: connectionName }).first();
  await (await connection.count() ? connection : connections.first()).dispatchEvent('click');
  const option = picker.locator('.model-option').filter({ hasText: modelId }).first();
  await expect(option).toBeVisible({ timeout: 15_000 });
  await option.dispatchEvent('click');
  await expect(picker).toHaveCount(0);
}

async function newBlankChat(page: Page) {
  await page.locator('.sidebar-primary').getByRole('button', { name: 'New chat', exact: true }).click();
  await expect(page).toHaveURL(/#\/chat$/);
}

async function newChat(page: Page) {
  await newBlankChat(page);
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

async function startWithModel(
  page: Page,
  request: APIRequestContext,
  modelId: string
) {
  const connection = await createConnection(
    request,
    `M004 mock ${Date.now()}-${Math.random().toString(16).slice(2, 8)}`
  );
  await page.goto('/');
  await newChat(page);
  await chooseModel(page, connection.name, modelId);
  return connection;
}

async function setAttachmentTools(request: APIRequestContext, enabled: boolean) {
  const response = await request.patch('/api/v1/settings', {
    headers,
    data: { attachment_tools_enabled: enabled }
  });
  expect(response.status()).toBe(200);
  expect((await response.json() as { attachment_tools_enabled: boolean }).attachment_tools_enabled)
    .toBe(enabled);
}

async function attach(page: Page, files: Array<[string, string, string]>) {
  await page.getByLabel('Attach files').setInputFiles(
    files.map(([name, fixtureName, mimeType]) => ({
      name,
      mimeType,
      buffer: fixtureName === 'inline-pixel' ? Buffer.from(PIXEL_PNG, 'base64') : fixture(fixtureName)
    }))
  );
}

const PIXEL_PNG = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==';

async function send(page: Page, text: string) {
  await expect(page.locator('.attachment-chip').filter({ hasText: 'Reading…' }))
    .toHaveCount(0, { timeout: 30_000 });
  await page.locator('#message-draft').fill(text);
  await page.getByRole('button', { name: 'Send message' }).click();
}

async function captured(request: APIRequestContext): Promise<CapturedRequest | null> {
  return await (await request.get(`${mockRoot}/__test/last-attachment-request`)).json() as CapturedRequest | null;
}

async function capturedWhen(
  request: APIRequestContext,
  predicate: (body: CapturedRequest) => boolean
): Promise<CapturedRequest> {
  let found: CapturedRequest | null = null;
  await expect.poll(async () => {
    const body = await captured(request);
    if (!body || !Array.isArray(body.messages) || !predicate(body)) return false;
    found = body;
    return true;
  }, { timeout: 20_000, intervals: [100, 200, 400] }).toBe(true);
  return found as CapturedRequest;
}

function toolMessages(body: CapturedRequest): CapturedMessage[] {
  return toolResults(body.messages);
}

function toolJson(body: CapturedRequest): Array<Record<string, unknown>> {
  return toolMessages(body).map(message => JSON.parse(String(message.content)) as Record<string, unknown>);
}

function advertisedTools(body: CapturedRequest): string[] {
  return (body.tools ?? []).map(tool => String(tool.function?.name ?? ''));
}

function inlineData(body: CapturedRequest): CapturedMessage | undefined {
  return body.messages.find(message => message.role === 'user'
    && String(message.content ?? '').includes('"type":"eggui.attachment_context.v1"'));
}

async function firstAttachmentId(request: APIRequestContext, conversationId: string) {
  const detail = await (await request.get(`/api/v1/conversations/${conversationId}`)).json() as ConversationDetail;
  for (const message of detail.messages) {
    const parts = JSON.parse(message.content_json) as Array<Record<string, unknown>>;
    for (const part of parts) {
      if (part.type === 'attachment' && typeof part.attachment_id === 'string') {
        return part.attachment_id;
      }
    }
  }
  throw new Error('conversation has no attachment part');
}

async function mockRemoteAssets(page: Page) {
  await page.route(/\/api\/v1\/(?:favicons|images)\?/, route => route.fulfill({
    status: 200,
    contentType: 'image/png',
    body: Buffer.from(PIXEL_PNG, 'base64')
  }));
}

mkdirSync(evidence, { recursive: true });

test.beforeEach(async ({ request }) => {
  await setAttachmentTools(request, true);
  await request.post(`${mockRoot}/__test/reset`);
});

test('list, search and read run in order and the answer links the page', async ({ page, request }) => {
  await startWithModel(page, request, 'file-tool-model');
  await attach(page, [['m004-report.pdf', 'm003-report.pdf', 'application/pdf']]);
  await expect(page.locator('.attachment-chip')).toContainText('2 pages', { timeout: 30_000 });
  await send(page, 'What is the budget on page 2?');

  const answer = page.locator('.message--assistant').last();
  await expect(answer).toContainText('The page two budget is 84 units.', { timeout: 30_000 });
  const citation = answer.locator('.markdown a[href*="/api/v1/attachments/"]').last();
  await expect(citation).toContainText('m004-report.pdf p.2');
  expect(await citation.getAttribute('href')).toMatch(/#page=2$/);
  await expect(answer.locator('.message-usage')).toContainText('Used 1 file');

  // The existing work disclosure carries the three file steps.
  const panel = answer.locator('.work-panel').first();
  if (!(await panel.getAttribute('open'))) {
    await panel.locator('summary').click();
  }
  const steps = panel.locator('.work-body');
  await expect(steps).toContainText('List 1 file');
  await expect(steps).toContainText('Search 1 file · "budget"');
  await expect(steps).toContainText('Read m004-report.pdf · p.2');

  const body = await capturedWhen(request, candidate => toolMessages(candidate).length >= 3);
  const names = advertisedTools(body);
  for (const name of fileTools) {
    expect(names).toContain(name);
  }
  const results = toolJson(body);
  expect(results).toHaveLength(3);
  for (const result of results) {
    expect(result.untrusted).toBe(true);
  }
  expect(results[0].tool).toBe('list_attachments');
  expect((results[0].attachments as Array<Record<string, unknown>>)[0]).toMatchObject({
    name: 'm004-report.pdf',
    state: 'ready',
    page_count: 2
  });
  expect(results[1].tool).toBe('search_attachments');
  const searchResults = results[1].results as Array<Record<string, unknown>>;
  expect(searchResults.length).toBeGreaterThan(0);
  expect(searchResults.every(result => result.alias === 'A1')).toBe(true);
  expect(searchResults.some(result => result.page_end === 2)).toBe(true);
  expect(results[2].tool).toBe('read_attachment');
  expect(String(results[2].text)).toContain('84');
  expect(results[2].page_start).toBe(2);

  await page.screenshot({ path: resolve(evidence, 'm004-file-tools-desktop.png'), fullPage: true });
  await page.setViewportSize({ width: 390, height: 844 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)).toBe(false);
  await page.screenshot({ path: resolve(evidence, 'm004-file-tools-mobile.png'), fullPage: true });
});

test('the seventh file call is refused in the browser', async ({ page, request }) => {
  await startWithModel(page, request, 'file-tool-budget-model');
  await attach(page, [['m004-budget.pdf', 'm003-report.pdf', 'application/pdf']]);
  await expect(page.locator('.attachment-chip')).toContainText('2 pages', { timeout: 30_000 });
  await send(page, 'List the files until the tool budget stops you.');

  const answer = page.locator('.message--assistant').last();
  await expect(answer).toContainText('The seventh file call was refused: budget_calls.', { timeout: 30_000 });

  const body = await capturedWhen(request, candidate => toolMessages(candidate).length >= 7);
  const results = toolJson(body);
  expect(results).toHaveLength(7);
  expect(results[6].error).toBe('budget_calls');
  for (const result of results.slice(0, 6)) {
    expect(result.count).toBe(1);
  }
  await page.screenshot({ path: resolve(evidence, 'm004-budget-refused-desktop.png'), fullPage: true });
});

test('a foreign attachment ID is rejected without disclosure', async ({ page, request }) => {
  const connection = await startWithModel(page, request, 'file-tool-model');
  await attach(page, [['m004-own.pdf', 'm003-report.pdf', 'application/pdf']]);
  await expect(page.locator('.attachment-chip')).toContainText('2 pages', { timeout: 30_000 });
  await send(page, 'What is the budget on page 2?');
  await expect(page.locator('.message--assistant').last())
    .toContainText('The page two budget is 84 units.', { timeout: 30_000 });
  const firstConversation = page.url().split('/').pop() as string;
  const foreignId = await firstAttachmentId(request, firstConversation);

  // A second chat in the same workspace must not inherit the first branch.
  await newChat(page);
  await chooseModel(page, connection.name, 'file-tool-scope-model');
  await attach(page, [['m004-other.pdf', 'm003-report.pdf', 'application/pdf']]);
  await expect(page.locator('.attachment-chip')).toContainText('2 pages', { timeout: 30_000 });
  await send(page, `Try foreign-id: ${foreignId}`);

  const answer = page.locator('.message--assistant').last();
  await expect(answer).toContainText('The foreign file was rejected: not_in_branch.', { timeout: 30_000 });
  await expect(answer).not.toContainText(foreignId);
  const body = await capturedWhen(request, candidate => {
    const results = toolJson(candidate);
    return results.some(result => result.tool === 'read_attachment');
  });
  const rejected = toolJson(body).find(result => result.tool === 'read_attachment');
  expect(rejected?.error).toBe('not_in_branch');
  expect(String(rejected?.message)).not.toContain(foreignId);
  await page.screenshot({ path: resolve(evidence, 'm004-branch-scope-desktop.png'), fullPage: true });
});

test('disabling the setting removes file tools but keeps inline excerpts', async ({ page, request }) => {
  await startWithModel(page, request, 'file-tool-off-model');
  const conversationId = page.url().split('/').pop() as string;

  // The owner path: Settings -> Tools -> Attachment file tools.
  await gotoSettings(page, 'tools');
  const toolsSection = page.locator('#settings-row-attachment-file-tools');
  const toggle = page.getByLabel('Attachment file tools');
  await expect(toggle).toBeChecked();
  await expect(toolsSection).toContainText('keeps the inline excerpts');
  await toggle.click();
  await expect(toggle).not.toBeChecked();
  await expect.poll(async () => (await (await request.get('/api/v1/settings')).json() as {
    attachment_tools_enabled: boolean;
  }).attachment_tools_enabled).toBe(false);
  await page.screenshot({ path: resolve(evidence, 'm004-settings-toggle-off-desktop.png'), fullPage: true });

  await page.goto(`/#/chat/${conversationId}`);
  await attach(page, [['m004-inline.pdf', 'm003-report.pdf', 'application/pdf']]);
  await expect(page.locator('.attachment-chip')).toContainText('2 pages', { timeout: 30_000 });
  await send(page, 'What is the budget on page 2?');

  const answer = page.locator('.message--assistant').last();
  await expect(answer)
    .toContainText('File tools are unavailable. Inline excerpts are present: yes.', { timeout: 30_000 });
  const body = await capturedWhen(request, candidate => Boolean(inlineData(candidate)));
  expect(advertisedTools(body).some(name => fileTools.includes(name))).toBe(false);
  expect(inlineData(body)).toBeTruthy();
  await page.screenshot({ path: resolve(evidence, 'm004-setting-off-desktop.png'), fullPage: true });
  await setAttachmentTools(request, true);
});

test('an image-only chat receives no file tools', async ({ page, request }) => {
  const connection = await createConnection(
    request,
    `M004 image ${Date.now()}-${Math.random().toString(16).slice(2, 8)}`
  );
  const capability = { [`${connection.id}:file-tool-off-model`]: 'images_allowed' };
  const patched = await request.patch('/api/v1/settings', {
    headers,
    data: { attachment_capabilities: capability }
  });
  expect(patched.status()).toBe(200);

  await page.goto('/');
  await newChat(page);
  await chooseModel(page, connection.name, 'file-tool-off-model');
  await attach(page, [['m004-pixel.png', 'inline-pixel', 'image/png']]);
  await expect(page.locator('.attachment-chip')).toContainText('Stored', { timeout: 30_000 });
  await send(page, 'What is in the image?');

  const answer = page.locator('.message--assistant').last();
  await expect(answer)
    .toContainText('File tools are unavailable. Inline excerpts are present: no.', { timeout: 30_000 });
  const body = await capturedWhen(request, candidate =>
    candidate.messages.some(message => message.role === 'user'
      && Array.isArray(message.content)
      && message.content.some(part => (part as { type?: string }).type === 'image_url')));
  expect(advertisedTools(body).some(name => fileTools.includes(name))).toBe(false);
  await page.screenshot({ path: resolve(evidence, 'm004-image-only-desktop.png'), fullPage: true });
});

test('deep research never advertises a file tool', async ({ page, request }) => {
  test.setTimeout(90_000);
  await mockRemoteAssets(page);
  await startWithModel(page, request, 'deep-partial-model');
  await attach(page, [['m004-deep.pdf', 'm003-report.pdf', 'application/pdf']]);
  await expect(page.locator('.attachment-chip')).toContainText('2 pages', { timeout: 30_000 });
  await send(page, '@deepresearch Compare fixture partial sources');
  await expect(page.getByText('Response complete.')).toBeVisible({ timeout: 60_000 });
  await expect(page.locator('.message--assistant .research-paper-card'))
    .toContainText('Fixture Academic Research Report');

  const advertised = await (await request.get(`${mockRoot}/__test/file-tools-advertised`)).json() as { count: number };
  expect(advertised.count).toBe(0);
  await page.screenshot({ path: resolve(evidence, 'm004-deep-no-file-tools-desktop.png'), fullPage: true });
});
