import { execFileSync } from 'node:child_process';
import { mkdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { mockProviderUrl, toolResults } from './test-config';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const mockOrigin = mockProviderUrl;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/integration/014');
const fixtureHost = new URL(mockOrigin).host;
const BROWSER_TOOLS = [
  'browser_navigate',
  'browser_back',
  'browser_snapshot',
  'browser_click',
  'browser_type',
  'browser_press',
  'browser_wait',
  'browser_screenshot',
  'browser_upload'
];

function dataDir(): string {
  return resolve(process.cwd(), '..', process.env.EGGUI_E2E_DATA_DIR ?? 'target/e2e-data');
}

/** No browser process may outlive its run. */
function browserProcesses(): string {
  try {
    // Run pgrep directly so no shell wrapper carries the pattern in its
    // command line and matches itself on Linux.
    return execFileSync(
      'pgrep',
      ['-fl', `user-data-dir=${dataDir()}/browser/profile`],
      { encoding: 'utf8' }
    ).trim();
  } catch {
    return '';
  }
}

async function resetTools(request: APIRequestContext) {
  const response = await request.post('/api/v1/tools/reset', { headers });
  expect(response.status()).toBe(200);
}

async function browserSettings(request: APIRequestContext, enabled: boolean, allowed: string[]) {
  const response = await request.patch('/api/v1/settings', {
    headers,
    data: { browser_enabled: enabled, browser_allowed_hosts: allowed }
  });
  expect(response.status()).toBe(200);
  return await response.json() as Record<string, unknown>;
}

async function enableBrowserTools(request: APIRequestContext) {
  for (const tool of BROWSER_TOOLS) {
    const response = await request.patch(`/api/v1/tools/${tool}`, {
      headers,
      data: { enabled: true }
    });
    expect(response.status(), tool).toBe(200);
  }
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

async function newChat(page: Page, request: APIRequestContext) {
  await page.locator('.sidebar-primary').getByRole('button', { name: 'New chat', exact: true }).click();
  await expect(page).toHaveURL(/#\/chat$/);
  const created = await request.post('/api/v1/conversations', { headers, data: {} });
  expect(created.status()).toBe(201);
  const conversation = await created.json() as { id: string };
  await page.goto(`/#/chat/${conversation.id}`);
  // The client binds the conversation only after it has applied the route.
  // A message sent before that lands on a conversation the client makes for
  // itself, so wait for the header that marks the route as applied.
  await expect(page.locator('.chat-header')).toBeVisible({ timeout: 30_000 });
  return conversation.id as string;
}

async function send(page: Page, text: string) {
  await page.locator('#message-draft').fill(text);
  await page.getByRole('button', { name: 'Send message' }).click();
}

test.describe.configure({ mode: 'serial' });

test.beforeAll(() => {
  mkdirSync(evidence, { recursive: true });
});

test.afterAll(async ({ request }) => {
  // Restore the shared data directory for later specs.
  await resetTools(request);
  await browserSettings(request, false, []);
});

test('the fixture flow runs through real Chrome and reaches the library', async ({ page, request }) => {
  test.setTimeout(180_000);
  await resetTools(request);
  const settings = await browserSettings(request, true, [fixtureHost]);
  expect(settings.browser_enabled).toBe(true);
  expect(settings.browser_allowed_hosts).toEqual([fixtureHost]);
  // The build fact is real: a machine without a supported browser reports null.
  expect(typeof settings.browser_installed === 'string' ? settings.browser_installed : '').not.toBe('');
  await enableBrowserTools(request);

  const connection = await createConnection(
    request,
    `M014 browser ${Date.now()}-${Math.random().toString(16).slice(2, 8)}`
  );
  await page.goto('/');
  await newChat(page, request);
  await chooseModel(page, connection.name, 'browser-model');
  await send(page, 'open the fixture site, fill the form and download the report');

  await expect(page.getByText('The screenshot and the downloaded report are in the library.')).toBeVisible({
    timeout: 150_000
  });
  await expect(page.getByText('The fixture form was submitted.', { exact: false })).toBeVisible();

  // The work panel names each browser action, which proves the tools ran
  // rather than a web_fetch fallback.
  const answer = page.locator('.message--assistant').last();
  const panel = answer.locator('.work-panel').first();
  if (!(await panel.getAttribute('open'))) {
    await panel.locator('summary').click();
  }
  for (const label of ['browser_navigate', 'browser_type', 'browser_click', 'browser_screenshot']) {
    await expect(panel).toContainText(label);
  }

  // The provider received the real tool results, not a summary: the navigate
  // result carries a URL and title, the click result carries a snapshot that
  // contains the text the fixture's own script wrote.
  const mockRoot = new URL(mockOrigin).origin;
  const last = await (await request.get(`${mockRoot}/__test/last-request`)).json() as {
    messages: Array<{ role: string; content?: unknown }>;
  };
  const results = toolResults(last.messages)
    .map(message => JSON.parse(String(message.content)) as Record<string, unknown>);
  const navigate = results.find(result => result.tool === 'browser_navigate');
  expect(navigate, JSON.stringify(results)).toBeTruthy();
  expect(navigate!.untrusted).toBe(true);
  expect(String(navigate!.url)).toContain('/browser-fixture/');
  expect(String(navigate!.title)).toBe('Browser fixture');
  const snapshotText = results
    .map(result => String((result.snapshot as Record<string, unknown> | undefined)?.text ?? ''))
    .join('\n');
  expect(snapshotText).toContain('Thank you widgets');
  const screenshotResult = results.find(result => result.tool === 'browser_screenshot');
  expect(screenshotResult, JSON.stringify(results)).toBeTruthy();
  expect(String(screenshotResult!.attachment_id)).not.toBe('');

  // The real side effects: a PNG screenshot and the downloaded text file are
  // attachments with Library rows.
  const library = await request.get('/api/v1/library/assets?limit=50', { headers });
  expect(library.status()).toBe(200);
  const assets = await library.json() as Array<{ name: string; kind: string; media_type: string }>;
  expect(Array.isArray(assets), JSON.stringify(assets)).toBe(true);
  const report = assets.find(asset => asset.name === 'browser-fixture-report.txt');
  expect(report, JSON.stringify(assets)).toBeTruthy();
  expect(report!.media_type).toContain('text/plain');
  const screenshot = assets.find(asset => asset.kind.includes('image') || asset.media_type === 'image/png');
  expect(screenshot, JSON.stringify(assets)).toBeTruthy();

  await page.screenshot({
    path: resolve(evidence, 'm014-fixture-flow.png'),
    fullPage: true,
    animations: 'disabled'
  });

  // The run is over; no browser process may remain.
  let orphans = browserProcesses();
  for (let attempt = 0; attempt < 20 && orphans; attempt += 1) {
    await page.waitForTimeout(250);
    orphans = browserProcesses();
  }
  expect(orphans, `orphan browser processes: ${orphans}`).toBe('');
});

test('a private address is refused before it loads', async ({ page, request }) => {
  test.setTimeout(120_000);
  await resetTools(request);
  await browserSettings(request, true, [fixtureHost]);
  await enableBrowserTools(request);
  const connection = await createConnection(
    request,
    `M014 private ${Date.now()}-${Math.random().toString(16).slice(2, 8)}`
  );
  await page.goto('/');
  await newChat(page, request);
  await chooseModel(page, connection.name, 'browser-private-model');
  await send(page, 'open the metadata endpoint');

  await expect(page.getByText(/Private navigation result: blocked twice/)).toBeVisible({ timeout: 90_000 });
  await page.screenshot({
    path: resolve(evidence, 'm014-private-address-blocked.png'),
    fullPage: true,
    animations: 'disabled'
  });
  const mockRoot = new URL(mockOrigin).origin;
  const last = await (await request.get(`${mockRoot}/__test/last-request`)).json() as {
    messages: Array<{ role: string; content?: unknown }>;
  };
  const results = toolResults(last.messages)
    .map(message => JSON.parse(String(message.content)) as Record<string, unknown>);
  const refusals = results.filter(result => result.tool === 'browser_navigate');
  expect(refusals, JSON.stringify(results)).toHaveLength(2);
  for (const refusal of refusals) {
    expect(refusal.error).toBe('browser_url_blocked');
    expect(refusal.untrusted).toBe(true);
  }
  expect(String(refusals[1].url)).toContain('/browser-fixture/redirect-to-private');
});

test('a password field is refused before any input event', async ({ page, request }) => {
  test.setTimeout(120_000);
  await resetTools(request);
  await browserSettings(request, true, [fixtureHost]);
  await enableBrowserTools(request);
  const connection = await createConnection(
    request,
    `M014 credential ${Date.now()}-${Math.random().toString(16).slice(2, 8)}`
  );
  await page.goto('/');
  await newChat(page, request);
  await chooseModel(page, connection.name, 'browser-credential-model');
  await send(page, 'sign in with the password field');

  await expect(page.getByText(/Credential result: refused/)).toBeVisible({ timeout: 90_000 });
  const mockRoot = new URL(mockOrigin).origin;
  const last = await (await request.get(`${mockRoot}/__test/last-request`)).json() as {
    messages: Array<{ role: string; content?: unknown }>;
  };
  const results = toolResults(last.messages)
    .map(message => JSON.parse(String(message.content)) as Record<string, unknown>);
  const refusal = results.find(result => result.tool === 'browser_type');
  expect(refusal, JSON.stringify(results)).toBeTruthy();
  expect(refusal!.error).toBe('browser_credential_field');
  await page.screenshot({
    path: resolve(evidence, 'm014-credential-refused.png'),
    fullPage: true,
    animations: 'disabled'
  });
});

test('the profile reset action reports whether it removed anything', async ({ request }) => {
  await browserSettings(request, false, []);
  const first = await request.post('/api/v1/browser/profile/reset', { headers });
  expect(first.status()).toBe(200);
  const firstBody = await first.json() as { reset: boolean };
  expect(typeof firstBody.reset).toBe('boolean');
  const second = await request.post('/api/v1/browser/profile/reset', { headers });
  expect(second.status()).toBe(200);
  expect((await second.json() as { reset: boolean }).reset).toBe(false);
});

test('an invalid allowlist entry is refused', async ({ request }) => {
  const response = await request.patch('/api/v1/settings', {
    headers,
    data: { browser_allowed_hosts: ['http://127.0.0.1:4284'] }
  });
  expect(response.status()).toBe(400);
  const body = await response.json() as { code: string };
  expect(body.code).toBe('invalid_settings');
});
