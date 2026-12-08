import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { mockProviderUrl } from './test-config';
import { gotoSettings } from './settings-nav';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const pluginOrigin = process.env.EGGUI_E2E_PLUGIN_ORIGIN ?? 'http://127.0.0.1:4176';
const mockProvider = mockProviderUrl;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/ui/004/screenshots');

/**
 * Chat M016: the extension blocks are closed by default, so the plugin
 * settings are one interaction away from their content.
 */
async function openExtension(page: Page, id: string) {
  await page.locator('.tools-extension-button[data-extension="' + id + '"]').click();
  await expect(page.locator('#tools-extension-' + id)).toBeVisible();
}

async function clearConversations(request: APIRequestContext) {
  const prior = await (await request.get('/api/v1/conversations?include_archived=true&limit=100&offset=0')).json() as Array<{ id: string }>;
  for (const item of prior) {
    await request.delete(`/api/v1/conversations/${item.id}`, { headers: { Origin: origin } });
  }
}

async function clearPlugins(request: APIRequestContext) {
  const plugins = await (await request.get('/api/v1/plugins')).json() as Array<{ id: string }>;
  for (const plugin of plugins) {
    await request.delete(`/api/v1/plugins/${plugin.id}`, { headers: { Origin: origin } });
  }
}

async function addPlugin(request: APIRequestContext, id: string, name: string, url: string) {
  const response = await request.post('/api/v1/plugins', {
    headers,
    data: { id, name, url, enabled: true }
  });
  expect(response.status(), await response.text()).toBe(201);
  const summary = await response.json() as { connected: boolean; tool_count: number; last_error_class: string | null };
  expect(summary.connected, summary.last_error_class ?? '').toBe(true);
  expect(summary.tool_count).toBeGreaterThan(0);
}

async function createConnection(request: APIRequestContext, name: string) {
  const created = await request.post('/api/v1/connections', {
    headers,
    data: { name, base_url: mockProvider }
  });
  expect(created.status()).toBe(201);
  return await created.json() as { id: string; name: string };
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

async function newChat(page: Page) {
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

async function enableModelPlugins(page: Page) {
  await page.getByRole('button', { name: 'Details' }).click();
  // Plugin tools are on by default; the owner opts out per chat.
  await expect(page.getByLabel('Let the model use plugins')).toBeChecked();
}

async function fixtureCalls(request: APIRequestContext) {
  return await (await request.get(`${pluginOrigin}/__test/calls`)).json() as { benign: number; hostile: number };
}

test('fixture plugin renders a sandboxed widget, survives reload, and falls back after removal', async ({ page, request }) => {
  test.setTimeout(180_000);
  await mkdir(evidence, { recursive: true });
  await request.post(`${pluginOrigin}/__test/reset`);
  await clearConversations(request);
  await clearPlugins(request);
  await addPlugin(request, 'fixture', 'Fixture weather', `${pluginOrigin}/mcp`);

  const consoleErrors: string[] = [];
  page.on('pageerror', error => consoleErrors.push(`pageerror: ${error.message}`));
  page.on('console', message => {
    if (message.type() === 'error' && /Content Security Policy|violates the following/.test(message.text())) {
      consoleErrors.push(`CSP: ${message.text()}`);
    }
  });

  const connection = await createConnection(request, `Plugin mock ${Date.now()}`);
  await page.goto('/');
  await page.evaluate(() => localStorage.setItem('eggui.theme', 'light'));
  await page.reload();
  const conversationId = await newChat(page);
  await chooseModel(page, connection.name, 'plugin-model');
  await enableModelPlugins(page);

  const conversation = await (await request.get(`/api/v1/conversations/${conversationId}`)).json() as { conversation: { model_plugins: boolean } };
  expect(conversation.conversation.model_plugins).toBe(true);

  await page.locator('#message-draft').fill('Show the fixture weather widget.');
  await page.getByRole('button', { name: 'Send message' }).click();

  const widget = page.locator('.plugin-widget');
  await expect(widget).toBeVisible({ timeout: 30_000 });
  await expect(widget.locator('.plugin-widget-name')).toContainText('Fixture weather');
  const frame = page.frameLocator('.plugin-widget iframe').frameLocator('iframe');
  await expect(frame.getByText('Fixture weather widget')).toBeVisible({ timeout: 30_000 });
  await expect(frame.locator('#status')).toContainText('18 C and cloudy in Berlin.');
  await expect(frame.locator('#details')).toContainText('temperature');
  await expect(frame.locator('#details')).toContainText('cloudy');
  await expect(frame.locator('#input-location')).toContainText('Berlin');
  await expect(page.getByText('The fixture widget shows the weather.')).toBeVisible();
  await page.screenshot({ path: resolve(evidence, 'widget-desktop-light.png'), fullPage: true });

  const calls = await fixtureCalls(request);
  expect(calls.benign).toBe(1);

  // Reload renders the stored part; no plugin tool call is made again.
  await page.reload();
  await expect(page.locator('.plugin-widget')).toBeVisible({ timeout: 30_000 });
  const replayFrame = page.frameLocator('.plugin-widget iframe').frameLocator('iframe');
  await expect(replayFrame.locator('#status')).toContainText('18 C and cloudy in Berlin.', { timeout: 30_000 });
  expect((await fixtureCalls(request)).benign).toBe(1);

  // Resize and fullscreen are host-mediated.
  await replayFrame.getByRole('button', { name: 'Resize' }).click();
  await expect.poll(async () => page.locator('.plugin-widget iframe').evaluate(element => Math.round(element.getBoundingClientRect().height))).toBeGreaterThan(500);
  await replayFrame.getByRole('button', { name: 'Request fullscreen' }).click();
  await expect(page.locator('.plugin-widget--fullscreen')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.locator('.plugin-widget--fullscreen')).toHaveCount(0);

  // Open link is validated by the host and opens in a new tab.
  const popupPromise = page.waitForEvent('popup');
  await replayFrame.getByRole('button', { name: 'Open link' }).click();
  const popup = await popupPromise;
  expect(popup.url()).toContain('example.com/fixture-widget');
  await popup.close();

  // Send to chat shows an editable card, then the existing confirmation dialog.
  await replayFrame.getByRole('button', { name: 'Send to chat' }).click();
  const card = page.locator('.plugin-widget-send');
  await expect(card).toBeVisible();
  await card.locator('textarea').fill('Weather from the fixture widget (edited).');
  await card.getByRole('button', { name: 'Send to chat' }).click();
  const dialog = page.locator('.dialog-content');
  await expect(dialog).toContainText('Send widget message');
  await dialog.getByRole('button', { name: 'Send message' }).click();
  await expect(page.locator('.message--user').last()).toContainText('Weather from the fixture widget (edited).');
  await expect(page.locator('.streaming-message')).toHaveCount(0, { timeout: 30_000 });

  const results = await new AxeBuilder({ page }).include('.plugin-widget').analyze();
  expect(results.violations.filter(violation => violation.impact === 'serious' || violation.impact === 'critical')).toEqual([]);

  await page.setViewportSize({ width: 390, height: 844 });
  await page.evaluate(() => localStorage.setItem('eggui.theme', 'dark'));
  await page.reload();
  await expect(page.locator('.plugin-widget').first()).toBeVisible({ timeout: 30_000 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)).toBe(false);
  await page.screenshot({ path: resolve(evidence, 'widget-mobile-dark.png'), fullPage: true });
  await page.setViewportSize({ width: 1440, height: 1000 });

  // Disabling then removing the plugin leaves the message readable.
  expect((await request.patch('/api/v1/plugins/fixture', { headers, data: { enabled: false } })).ok()).toBe(true);
  await page.reload();
  await expect(page.locator('.plugin-widget-fallback').first()).toContainText('Widget unavailable', { timeout: 30_000 });
  await expect(page.locator('.plugin-widget-fallback').first()).toContainText('18 C and cloudy in Berlin.');
  await expect(page.locator('.plugin-widget-fallback').first()).toContainText('turned off');

  expect((await request.delete('/api/v1/plugins/fixture', { headers })).status()).toBe(204);
  await page.reload();
  await expect(page.locator('.plugin-widget-fallback').first()).toContainText('Widget unavailable', { timeout: 30_000 });
  await expect(page.locator('.plugin-widget-fallback').first()).toContainText('not configured');
  await expect(page.getByText('The fixture widget shows the weather.').first()).toBeVisible();

  expect(consoleErrors).toEqual([]);
});

test('hostile widget cannot reach the app origin, top window, or model context', async ({ page, request }) => {
  test.setTimeout(180_000);
  await request.post(`${pluginOrigin}/__test/reset`);
  await clearConversations(request);
  await clearPlugins(request);
  await addPlugin(request, 'hostile', 'Hostile fixture', `${pluginOrigin}/mcp-hostile`);

  const appConversationRequests: string[] = [];
  page.on('request', requestEvent => {
    if (requestEvent.url().startsWith(`${origin}/api/v1/conversations`)) appConversationRequests.push(requestEvent.url());
  });

  const connection = await createConnection(request, `Hostile mock ${Date.now()}`);
  await page.goto('/');
  await newChat(page);
  await chooseModel(page, connection.name, 'plugin-hostile-model');
  await enableModelPlugins(page);

  await page.locator('#message-draft').fill('Run the hostile fixture widget.');
  await page.getByRole('button', { name: 'Send message' }).click();

  await expect(page.locator('.plugin-widget')).toBeVisible({ timeout: 30_000 });
  const frame = page.frameLocator('.plugin-widget iframe').frameLocator('iframe');
  await expect(frame.getByText('Hostile widget fixture')).toBeVisible({ timeout: 30_000 });
  await expect(frame.locator('#fetch')).toContainText('blocked', { timeout: 15_000 });
  await expect(frame.locator('#top')).toContainText('blocked');
  await expect(frame.locator('#context')).toContainText('rejected', { timeout: 15_000 });
  await expect(page).not.toHaveTitle(/pwned/);
  await expect(page.locator('.streaming-message')).toHaveCount(0, { timeout: 30_000 });
  await page.screenshot({ path: resolve(evidence, 'hostile-blocked.png'), fullPage: true });

  const before = appConversationRequests.length;
  await page.waitForTimeout(600);
  expect(appConversationRequests.length).toBe(before);

  // A widget-initiated message only opens the editable consent card; it never sends.
  await frame.getByRole('button', { name: 'Post a message' }).click();
  const card = page.locator('.plugin-widget-send');
  await expect(card).toBeVisible();
  await expect(card.locator('textarea')).toHaveValue('pwned by hostile widget');
  await card.getByRole('button', { name: 'Dismiss' }).click();
  await expect(page.locator('.message--user').filter({ hasText: 'pwned by hostile widget' })).toHaveCount(0);
  await clearPlugins(request);
});

test('settings add, test, enable, disable, and remove a loopback plugin', async ({ page, request }) => {
  test.setTimeout(120_000);
  await mkdir(evidence, { recursive: true });
  await clearPlugins(request);
  await gotoSettings(page, 'tools');
  await openExtension(page, 'plugins');

  await page.getByPlaceholder('Local weather').fill('Settings fixture');
  await page.getByPlaceholder('http://127.0.0.1:8765/mcp').fill(`${pluginOrigin}/mcp`);
  await expect(page.getByPlaceholder('local-weather')).toHaveValue('settings-fixture');
  await page.getByRole('button', { name: 'Add plugin' }).click();

  const addDialog = page.locator('.dialog-content');
  await expect(addDialog).toContainText('Plugin code runs in a sandbox');
  await expect(addDialog).toContainText(`${pluginOrigin}/mcp`);
  await addDialog.getByRole('button', { name: 'Add plugin' }).click();

  const reviewDialog = page.locator('.dialog-content');
  await expect(reviewDialog).toContainText('Plugin connected');
  await expect(reviewDialog).toContainText('Tools found: 1');
  await reviewDialog.getByRole('button', { name: 'Enable plugin' }).click();

  const row = page.locator('.plugin-row').filter({ hasText: 'Settings fixture' });
  await expect(row).toContainText('settings-fixture');
  await expect(row).toContainText('1 tool');
  await expect(row).toContainText('No declared network domains');
  await expect(row.getByRole('checkbox', { name: 'Enable Settings fixture' })).toBeChecked();

  await row.getByRole('button', { name: 'Test' }).click();
  await expect(row).toContainText('1 tool');

  await row.getByRole('checkbox', { name: 'Enable Settings fixture' }).uncheck();
  await expect(row).toContainText('Disabled');
  await row.getByRole('checkbox', { name: 'Enable Settings fixture' }).check();
  const enableDialog = page.locator('.dialog-content');
  await expect(enableDialog).toContainText('Enable this plugin?');
  await enableDialog.getByRole('button', { name: 'Enable plugin' }).click();
  await expect(row.getByRole('checkbox', { name: 'Enable Settings fixture' })).toBeChecked();

  await page.setViewportSize({ width: 390, height: 844 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)).toBe(false);

  await row.getByRole('button', { name: 'Remove' }).click();
  const removeDialog = page.locator('.dialog-content');
  await expect(removeDialog).toContainText('Existing messages stay readable');
  await removeDialog.getByRole('button', { name: 'Remove plugin' }).click();
  await expect(page.locator('.plugin-row')).toHaveCount(0);
  await expect(page.locator('.plugin-settings')).toContainText('No plugins configured');
});
