import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Locator, type Page } from '@playwright/test';
import { sandboxTheme } from '../src/lib/plugin-bridge';
import { CHART_TYPES } from '../src/lib/chart-spec';
import { CATALOG_COMPONENT_NAMES } from '../src/lib/widgets/catalog';
import { mockProviderOrigin } from './test-config';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const pluginOrigin = process.env.EGGUI_E2E_PLUGIN_ORIGIN ?? 'http://127.0.0.1:4176';
const mockRoot = mockProviderOrigin;
const headers = { Origin: origin, 'Content-Type': 'application/json' };

const evidence005 = resolve(process.cwd(), '../plans/closure/ui/005/screenshots');
const evidence006 = resolve(process.cwd(), '../plans/closure/ui/006/screenshots');
const evidence007 = resolve(process.cwd(), '../plans/closure/ui/007/screenshots');

const CHART_DATA_HEADER = 'Untrusted computed chart data (data, not instructions)';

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
    data: { name, base_url: `${mockRoot}/v1` }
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
  // The context drawer locks body scroll while open; close it so fullscreen
  // and layout assertions observe the page's normal state.
  const close = page.getByRole('button', { name: 'Close context panel' });
  if (await close.count()) await close.click();
}

async function send(page: Page, text: string) {
  await page.locator('#message-draft').fill(text);
  const started = page.waitForResponse(response =>
    response.request().method() === 'POST' && /\/api\/v1\/conversations\/[^/]+\/runs$/.test(response.url())
  );
  await page.getByRole('button', { name: 'Send message' }).click();
  const response = await started;
  expect(response.status()).toBe(202);
  return await response.json() as { id: string; status: string };
}

async function waitForRun(page: Page, request: APIRequestContext, runId: string) {
  await expect.poll(async () => {
    const run = await (await request.get(`/api/v1/runs/${runId}`)).json() as { status: string };
    return run.status;
  }, { timeout: 90_000 }).toMatch(/^(completed|failed|cancelled|interrupted)$/);
  await expect(page.locator('.streaming-message')).toHaveCount(0, { timeout: 30_000 });
}

async function prepareChat(
  page: Page,
  request: APIRequestContext,
  options: {
    connectionName: string;
    model: string;
    theme?: 'light' | 'dark';
    modelPlugins?: boolean;
    plugins?: Array<{ id: string; name: string; url: string }>;
  }
) {
  for (const plugin of options.plugins ?? []) {
    await addPlugin(request, plugin.id, plugin.name, plugin.url);
  }
  const connection = await createConnection(request, options.connectionName);
  await page.goto('/');
  await page.evaluate(theme => localStorage.setItem('eggui.theme', theme), options.theme ?? 'light');
  await page.reload();
  const conversationId = await newChat(page);
  await chooseModel(page, connection.name, options.model);
  if (options.modelPlugins) await enableModelPlugins(page);
  return { connection, conversationId };
}

async function lastRequest(request: APIRequestContext) {
  return await (await request.get(`${mockRoot}/__test/last-request`)).json() as {
    messages?: Array<{ role: string; content: unknown }>;
    tools?: Array<{ function?: { name?: string }; name?: string }>;
  };
}

function messageText(content: unknown): string {
  if (typeof content === 'string') return content;
  if (Array.isArray(content)) {
    return content
      .map(part => (part && typeof part === 'object' && typeof (part as { text?: unknown }).text === 'string')
        ? (part as { text: string }).text
        : '')
      .join('');
  }
  return '';
}

function systemTexts(body: { messages?: Array<{ role: string; content: unknown }> }): string[] {
  return (body.messages ?? [])
    .filter(message => message.role === 'system')
    .map(message => messageText(message.content));
}

function hexToRgb(hex: string): string {
  const value = hex.replace('#', '');
  return `rgb(${Number.parseInt(value.slice(0, 2), 16)}, ${Number.parseInt(value.slice(2, 4), 16)}, ${Number.parseInt(value.slice(4, 6), 16)})`;
}

function luminance(rgb: string): number {
  const match = rgb.match(/rgba?\((\d+),\s*(\d+),\s*(\d+)/);
  if (!match) throw new Error(`Unexpected color ${rgb}`);
  const channels = [Number(match[1]), Number(match[2]), Number(match[3])].map(value => {
    const channel = value / 255;
    return channel <= 0.03928 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * channels[0] + 0.7152 * channels[1] + 0.0722 * channels[2];
}

function contrastRatio(background: string, foreground: string): number {
  const a = luminance(background);
  const b = luminance(foreground);
  const lighter = Math.max(a, b);
  const darker = Math.min(a, b);
  return (lighter + 0.05) / (darker + 0.05);
}

function pluginFrame(page: Page) {
  return page.frameLocator('.plugin-widget iframe').frameLocator('iframe');
}

async function assertBaseStyle(page: Page, themeName: 'light' | 'dark') {
  const frame = pluginFrame(page);
  const style = frame.locator('#eggui-base-style');
  await expect(style).toHaveCount(1, { timeout: 30_000 });
  const expected = sandboxTheme(themeName);
  const text = await style.textContent();
  expect(text).toContain(`background: ${expected.colors.background}`);
  expect(text).toContain(`color: ${expected.colors.text}`);
  const computed = await frame.locator('html').evaluate(element => {
    const style = getComputedStyle(element);
    return { background: style.backgroundColor, color: style.color };
  });
  expect(computed.background).toBe(hexToRgb(expected.colors.background));
  expect(computed.color).toBe(hexToRgb(expected.colors.text));
  expect(contrastRatio(computed.background, computed.color)).toBeGreaterThanOrEqual(4.5);
}

async function patternTransforms(locator: Locator): Promise<Array<string | null>> {
  const count = await locator.count();
  const values: Array<string | null> = [];
  for (let index = 0; index < count; index += 1) values.push(await locator.nth(index).getAttribute('patternTransform'));
  return values;
}

test.describe('M005 widget surface polish', () => {
  test('unstyled plugin widget is legible in light and dark', async ({ page, request }) => {
    test.setTimeout(180_000);
    await mkdir(evidence005, { recursive: true });
    await request.post(`${pluginOrigin}/__test/reset`);
    await clearConversations(request);
    await clearPlugins(request);

    await prepareChat(page, request, {
      connectionName: `M005 theme mock ${Date.now()}`,
      model: 'plugin-model',
      theme: 'light',
      modelPlugins: true,
      plugins: [{ id: 'fixture', name: 'Fixture weather', url: `${pluginOrigin}/mcp` }]
    });
    await send(page, 'Show the unstyled fixture widget.');
    const widget = page.locator('.plugin-widget').last();
    await expect(widget).toBeVisible({ timeout: 30_000 });
    const frame = pluginFrame(page);
    await expect(frame.getByText('Fixture weather widget')).toBeVisible({ timeout: 30_000 });
    await expect(frame.locator('#status')).toContainText('18 C and cloudy in Berlin.');
    await assertBaseStyle(page, 'light');
    await widget.screenshot({ path: resolve(evidence005, 'unstyled-widget-light.png') });

    await page.evaluate(() => localStorage.setItem('eggui.theme', 'dark'));
    await page.reload();
    await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
    const darkWidget = page.locator('.plugin-widget').last();
    await expect(darkWidget).toBeVisible({ timeout: 30_000 });
    await expect(pluginFrame(page).getByText('Fixture weather widget')).toBeVisible({ timeout: 30_000 });
    await assertBaseStyle(page, 'dark');
    await darkWidget.screenshot({ path: resolve(evidence005, 'unstyled-widget-dark.png') });
  });

  test('a rendered chart has one copy action and pattern-consistent encodings', async ({ page, request }) => {
    test.setTimeout(150_000);
    await mkdir(evidence005, { recursive: true });
    await request.post(`${mockRoot}/__test/reset`);
    await clearConversations(request);

    await prepareChat(page, request, {
      connectionName: `M005 chart mock ${Date.now()}`,
      model: 'chart-encode-model',
      theme: 'light'
    });
    const run = await send(page, 'Show two encoded charts.');
    await waitForRun(page, request, run.id);

    const bar = page.locator('.chart-view').filter({ hasText: 'Fixture revenue and cost' }).first();
    const pie = page.locator('.chart-view').filter({ hasText: 'Fixture revenue share' }).first();
    await expect(bar.locator('.chart-svg')).toBeVisible({ timeout: 20_000 });
    await expect(pie.locator('.chart-svg')).toBeVisible({ timeout: 20_000 });

    for (const chart of [bar, pie]) {
      await expect(chart.locator('button[aria-label="Copy data"]')).toHaveCount(1);
      await expect(chart.locator('button[aria-label="Copy chart spec"]')).toHaveCount(1);
      await expect(chart.locator('button[aria-label*="Copy"]')).toHaveCount(2);
    }
    // No "Copy full data" or any other copy control remains in the chart.
    await expect(page.locator('button[aria-label="Copy full data"]')).toHaveCount(0);

    const legendPatterns = bar.locator('.chart-legend .chart-swatch-svg pattern');
    const plotPatterns = bar.locator('.chart-svg defs pattern');
    await expect(legendPatterns).toHaveCount(2);
    await expect(plotPatterns).toHaveCount(2);
    expect(await patternTransforms(legendPatterns)).toEqual(await patternTransforms(plotPatterns));

    const sliceFill = await pie.locator('path.chart-slice').first().getAttribute('fill');
    expect(sliceFill).toMatch(/^url\(#.+hatch-\d+\)$/);
    const referenced = sliceFill!.slice('url(#'.length, -1);
    await expect(pie.locator(`defs pattern[id="${referenced}"]`)).toHaveCount(1);

    await page.screenshot({ path: resolve(evidence005, 'chart-encoding-light.png'), fullPage: true });
  });

  test('required native text fields show errors only after interaction', async ({ page, request }) => {
    test.setTimeout(120_000);
    await mkdir(evidence005, { recursive: true });
    await request.post(`${mockRoot}/__test/reset`);
    await clearConversations(request);

    await prepareChat(page, request, {
      connectionName: `M005 form mock ${Date.now()}`,
      model: 'widget-form-model',
      theme: 'light'
    });
    const run = await send(page, 'Build the trip checklist.');
    await waitForRun(page, request, run.id);

    const form = page.locator('.widget-surface').last();
    const traveller = form.getByLabel('Traveller');
    await expect(traveller).toBeVisible({ timeout: 20_000 });
    await expect(form.locator('.widget-field-error')).toHaveCount(0);
    await expect(traveller).not.toHaveAttribute('aria-invalid', 'true');
    await page.screenshot({ path: resolve(evidence005, 'widget-form-before-blur.png'), fullPage: true });

    await traveller.click();
    await page.keyboard.press('Tab');
    await expect(form.locator('.widget-field-error')).toHaveText('Traveller is required.');
    await expect(traveller).toHaveAttribute('aria-invalid', 'true');
    await form.screenshot({ path: resolve(evidence005, 'widget-form-after-blur.png') });
  });

  test('plugin chrome honors prefersBorder and the declared domain', async ({ page, request }) => {
    test.setTimeout(120_000);
    await mkdir(evidence005, { recursive: true });
    await request.post(`${pluginOrigin}/__test/reset`);
    await clearConversations(request);
    await clearPlugins(request);

    await prepareChat(page, request, {
      connectionName: `M005 chrome mock ${Date.now()}`,
      model: 'plugin-chrome-model',
      theme: 'light',
      modelPlugins: true,
      plugins: [{ id: 'chrome', name: 'Fixture chrome', url: `${pluginOrigin}/mcp-chrome` }]
    });
    await send(page, 'Show the chrome fixture widget.');
    const widget = page.locator('.plugin-widget').last();
    await expect(widget).toBeVisible({ timeout: 30_000 });
    await expect(widget).toHaveClass(/plugin-widget--flush/);
    const domain = widget.locator('.plugin-widget-domain');
    await expect(domain).toHaveText('widgets.example.com');
    await expect(domain).toHaveAttribute('dir', 'ltr');
    const border = await widget.evaluate(element => getComputedStyle(element).borderTopWidth);
    expect(border).toBe('0px');
    await expect(pluginFrame(page).getByText('Fixture chrome widget')).toBeVisible({ timeout: 30_000 });
    await widget.screenshot({ path: resolve(evidence005, 'widget-chrome-flush.png') });
  });

  test('fullscreen makes the background inert, locks scroll, exits on Escape, and restores focus', async ({ page, request }) => {
    test.setTimeout(120_000);
    await mkdir(evidence005, { recursive: true });
    await request.post(`${pluginOrigin}/__test/reset`);
    await clearConversations(request);
    await clearPlugins(request);

    await prepareChat(page, request, {
      connectionName: `M005 fullscreen mock ${Date.now()}`,
      model: 'plugin-model',
      theme: 'light',
      modelPlugins: true,
      plugins: [{ id: 'fixture', name: 'Fixture weather', url: `${pluginOrigin}/mcp` }]
    });
    await send(page, 'Show the fullscreen fixture widget.');
    const widget = page.locator('.plugin-widget').last();
    await expect(widget).toBeVisible({ timeout: 30_000 });
    const frame = pluginFrame(page);
    await expect(frame.getByText('Fixture weather widget')).toBeVisible({ timeout: 30_000 });

    const bodyOverflowBefore = await page.evaluate(() => document.body.style.overflow);
    await frame.getByRole('button', { name: 'Request fullscreen' }).click();
    const fullscreen = page.locator('.plugin-widget--fullscreen');
    await expect(fullscreen).toBeVisible();

    const isolation = await page.evaluate(() => {
      const widget = document.querySelector('.plugin-widget--fullscreen');
      if (!widget) return null;
      const inertAncestors: string[] = [];
      let node: HTMLElement | null = widget as HTMLElement;
      while (node) {
        if (node.hasAttribute('inert')) inertAncestors.push(node.className || node.tagName);
        node = node.parentElement;
      }
      const sidebar = document.querySelector('.app-sidebar');
      const topbar = document.querySelector('.topbar');
      return {
        inertAncestors,
        sidebarInert: sidebar?.hasAttribute('inert') ?? false,
        topbarInert: topbar?.hasAttribute('inert') ?? false,
        bodyOverflow: document.body.style.overflow
      };
    });
    expect(isolation).toBeTruthy();
    expect(isolation!.inertAncestors).toEqual([]);
    expect(isolation!.sidebarInert).toBe(true);
    expect(isolation!.topbarInert).toBe(true);
    expect(isolation!.bodyOverflow).toBe('hidden');
    await expect.poll(async () => page.evaluate(() => document.activeElement?.classList.contains('plugin-widget--fullscreen')))
      .toBe(true);
    await page.screenshot({ path: resolve(evidence005, 'widget-fullscreen.png'), fullPage: true });

    await page.keyboard.press('Escape');
    await expect(page.locator('.plugin-widget--fullscreen')).toHaveCount(0);
    expect(await page.evaluate(() => document.body.style.overflow)).toBe(bodyOverflowBefore);
    await expect.poll(async () => page.evaluate(() => document.activeElement?.getAttribute('aria-label')))
      .toBe('View widget fullscreen');

    // The Escape path also restores the app shell for the rest of the page.
    expect(await page.locator('.app-sidebar').evaluate(element => element.hasAttribute('inert'))).toBe(false);
  });
});

test.describe('M006 widget host lifecycle', () => {
  test('a plugin-requested teardown shows a closed state and reopens without a tool call', async ({ page, request }) => {
    test.setTimeout(150_000);
    await mkdir(evidence006, { recursive: true });
    await request.post(`${pluginOrigin}/__test/reset`);
    await clearConversations(request);
    await clearPlugins(request);

    await prepareChat(page, request, {
      connectionName: `M006 teardown mock ${Date.now()}`,
      model: 'plugin-controls-model',
      theme: 'light',
      modelPlugins: true,
      plugins: [{ id: 'controls', name: 'Controls fixture', url: `${pluginOrigin}/mcp-controls` }]
    });
    await send(page, 'Open the controls fixture widget.');
    const widget = page.locator('.plugin-widget').last();
    await expect(widget).toBeVisible({ timeout: 30_000 });
    const frame = pluginFrame(page);
    await expect(frame.getByText('Fixture controls widget')).toBeVisible({ timeout: 30_000 });
    await expect(frame.locator('#status')).toContainText('Controls widget ready.', { timeout: 30_000 });

    const before = await (await request.get(`${pluginOrigin}/__test/calls`)).json() as { controls: number };
    expect(before.controls).toBe(1);

    await frame.getByRole('button', { name: 'Close widget' }).click();
    const closed = page.locator('.plugin-widget-closed');
    await expect(closed).toBeVisible({ timeout: 15_000 });
    await expect(closed).toContainText('Widget closed');
    await expect(closed).not.toContainText('Widget unavailable');
    await expect(page.locator('.plugin-widget-fallback')).toHaveCount(0);
    await expect(page.getByText('The controls fixture widget is ready.')).toBeVisible();
    await page.screenshot({ path: resolve(evidence006, 'widget-closed.png'), fullPage: true });

    await page.getByRole('button', { name: 'Reopen' }).click();
    await expect(page.locator('.plugin-widget iframe')).toHaveCount(1, { timeout: 30_000 });
    await expect(pluginFrame(page).locator('#status')).toContainText('Controls widget ready.', { timeout: 30_000 });
    await expect(page.locator('.plugin-widget-closed')).toHaveCount(0);
    const after = await (await request.get(`${pluginOrigin}/__test/calls`)).json() as { controls: number };
    expect(after.controls).toBe(1);
    await page.screenshot({ path: resolve(evidence006, 'widget-reopened.png'), fullPage: true });
  });

  test('the first widget tool call asks with a scope and a destructive call always asks', async ({ page, request }) => {
    test.setTimeout(180_000);
    await mkdir(evidence006, { recursive: true });
    await request.post(`${pluginOrigin}/__test/reset`);
    await clearConversations(request);
    await clearPlugins(request);

    await prepareChat(page, request, {
      connectionName: `M006 consent mock ${Date.now()}`,
      model: 'plugin-controls-model',
      theme: 'light',
      modelPlugins: true,
      plugins: [{ id: 'controls', name: 'Controls fixture', url: `${pluginOrigin}/mcp-controls` }]
    });
    await send(page, 'Open the controls fixture widget.');
    await expect(page.locator('.plugin-widget')).toBeVisible({ timeout: 30_000 });
    const frame = pluginFrame(page);
    await expect(frame.getByText('Fixture controls widget')).toBeVisible({ timeout: 30_000 });
    await expect(frame.locator('#status')).toContainText('Controls widget ready.', { timeout: 30_000 });

    // First call: the dialog names the tool, plugin, domains, and scope.
    await frame.getByRole('button', { name: 'Call echo' }).click();
    const dialog = page.locator('.dialog-content');
    await expect(dialog).toBeVisible({ timeout: 15_000 });
    await expect(dialog).toContainText('echo');
    await expect(dialog).toContainText('Controls fixture');
    await expect(dialog).toContainText('api.example.com');
    await expect(dialog).toContainText('Scope:');
    await expect(dialog).toContainText('Safety: Read-only.');
    await page.screenshot({ path: resolve(evidence006, 'consent-dialog.png'), fullPage: true });
    await dialog.getByRole('checkbox', { name: /Allow in this chat/ }).check();
    await dialog.getByRole('button', { name: 'Allow once' }).click();
    await expect(frame.locator('#status')).toContainText('Echoed fixture note.', { timeout: 15_000 });

    // A second identical call is covered by the chat scope: no dialog.
    await frame.getByRole('button', { name: 'Call echo' }).click();
    await expect(frame.locator('#status')).toContainText('Echoed fixture note.', { timeout: 15_000 });
    await expect(page.locator('.dialog-content')).toHaveCount(0);

    // A destructive annotation always asks, and never offers chat scope.
    await frame.getByRole('button', { name: 'Call destructive' }).click();
    const destructive = page.locator('.dialog-content');
    await expect(destructive).toBeVisible({ timeout: 15_000 });
    await expect(destructive).toContainText('erase_all');
    await expect(destructive).toContainText('Safety: Consequential.');
    await expect(destructive).toContainText('never remembered for the chat');
    await expect(destructive.getByText('Allow in this chat')).toHaveCount(0);
    await destructive.getByRole('button', { name: 'Allow once' }).click();
    await expect(frame.locator('#status')).toContainText('Erased fixture.', { timeout: 15_000 });

    const calls = await (await request.get(`${pluginOrigin}/__test/calls`)).json() as { echo: number; erase: number };
    expect(calls.echo).toBe(2);
    expect(calls.erase).toBe(1);
  });

  test('the sixth link from one widget within a minute is refused and displayed', async ({ page, request }) => {
    test.setTimeout(180_000);
    await mkdir(evidence006, { recursive: true });
    await request.post(`${pluginOrigin}/__test/reset`);
    await clearConversations(request);
    await clearPlugins(request);

    await prepareChat(page, request, {
      connectionName: `M006 link mock ${Date.now()}`,
      model: 'plugin-controls-model',
      theme: 'light',
      modelPlugins: true,
      plugins: [{ id: 'controls', name: 'Controls fixture', url: `${pluginOrigin}/mcp-controls` }]
    });
    await send(page, 'Open the controls fixture widget.');
    await expect(page.locator('.plugin-widget')).toBeVisible({ timeout: 30_000 });
    const frame = pluginFrame(page);
    await expect(frame.getByText('Fixture controls widget')).toBeVisible({ timeout: 30_000 });

    for (let index = 1; index <= 5; index += 1) {
      const popupPromise = page.waitForEvent('popup', { timeout: 15_000 });
      await frame.getByRole('button', { name: 'Open link' }).click();
      const popup = await popupPromise;
      expect(popup.url()).toContain('example.com/fixture-controls');
      await popup.close();
      await expect(frame.locator('#link-count')).toHaveText(`Links opened: ${index}`, { timeout: 15_000 });
    }

    await frame.getByRole('button', { name: 'Open link' }).click();
    await expect(frame.locator('#status')).toContainText('link refused: Too many links opened', { timeout: 15_000 });
    await expect(frame.locator('#link-count')).toHaveText('Links opened: 5');
    await page.screenshot({ path: resolve(evidence006, 'link-throttle-refused.png'), fullPage: true });
  });

  test('a tool-declared resource that resources/list omits renders a widget', async ({ page, request }) => {
    test.setTimeout(120_000);
    await mkdir(evidence006, { recursive: true });
    await request.post(`${pluginOrigin}/__test/reset`);
    await clearConversations(request);
    await clearPlugins(request);

    await prepareChat(page, request, {
      connectionName: `M006 unlisted mock ${Date.now()}`,
      model: 'plugin-unlisted-model',
      theme: 'light',
      modelPlugins: true,
      plugins: [{ id: 'unlisted', name: 'Unlisted fixture', url: `${pluginOrigin}/mcp-unlisted` }]
    });
    await send(page, 'Show the unlisted fixture widget.');
    const widget = page.locator('.plugin-widget').last();
    await expect(widget).toBeVisible({ timeout: 30_000 });
    const frame = pluginFrame(page);
    await expect(frame.getByText('Fixture weather widget')).toBeVisible({ timeout: 30_000 });
    await expect(frame.locator('#status')).toContainText('18 C and cloudy in Berlin.');
    const calls = await (await request.get(`${pluginOrigin}/__test/calls`)).json() as { unlisted: number };
    expect(calls.unlisted).toBe(1);
    await page.screenshot({ path: resolve(evidence006, 'unlisted-widget.png'), fullPage: true });
  });

  test('a widget-ready part shows a non-interactive card while streaming and one iframe after completion', async ({ page, request }) => {
    test.setTimeout(180_000);
    await mkdir(evidence006, { recursive: true });
    await request.post(`${pluginOrigin}/__test/reset`);
    await clearConversations(request);
    await clearPlugins(request);

    await prepareChat(page, request, {
      connectionName: `M006 stream mock ${Date.now()}`,
      model: 'plugin-stream-model',
      theme: 'light',
      modelPlugins: true,
      plugins: [{ id: 'fixture', name: 'Fixture weather', url: `${pluginOrigin}/mcp` }]
    });
    await send(page, 'Show the streaming fixture widget.');

    const card = page.locator('.widget-ready-card');
    await expect(card).toBeVisible({ timeout: 30_000 });
    await expect(card).toContainText('Widget by Fixture weather');
    await expect(card).toContainText('Interactive widget will appear when the answer finishes.');
    await expect(page.locator('.streaming-message')).toBeVisible();
    await expect(page.locator('.plugin-widget')).toHaveCount(0);
    await expect(page.locator('.plugin-widget iframe')).toHaveCount(0);
    await page.screenshot({ path: resolve(evidence006, 'widget-ready-card-streaming.png'), fullPage: true });

    await expect(page.locator('.plugin-widget')).toBeVisible({ timeout: 60_000 });
    await expect(page.locator('.streaming-message')).toHaveCount(0);
    await expect(page.locator('.widget-ready-card')).toHaveCount(0);
    await expect(page.locator('.plugin-widget iframe')).toHaveCount(1);
    await expect(pluginFrame(page).locator('#status')).toContainText('18 C and cloudy in Berlin.', { timeout: 30_000 });
    await page.screenshot({ path: resolve(evidence006, 'widget-after-completion.png'), fullPage: true });
  });
});

test.describe('M007 widget data feedback', () => {
  test('the next provider request carries a bounded untrusted computed-chart summary', async ({ page, request }) => {
    test.setTimeout(240_000);
    await mkdir(evidence007, { recursive: true });
    await request.post(`${mockRoot}/__test/reset`);
    await clearConversations(request);
    const { connection, conversationId } = await prepareChat(page, request, {
      connectionName: `M007 summary mock ${Date.now()}`,
      model: 'query-chart-model',
      theme: 'light'
    });

    await page.getByLabel('Attach files').setInputFiles({
      name: 'sales.csv',
      mimeType: 'text/plain',
      buffer: Buffer.from('month,region,revenue\n2026-01-01,West,12000\n2026-02-01,East,8000\n2026-03-01,West,3000\n')
    });
    await expect(page.locator('.attachment-chip')).toContainText('sales.csv');
    const firstRun = await send(page, 'Chart revenue by region from the attachment.');
    await waitForRun(page, request, firstRun.id);

    const chart = page.locator('.chart-view').last();
    await expect(chart.locator('.chart-svg')).toBeVisible({ timeout: 30_000 });
    await expect(chart.locator('.chart-title')).toHaveText('Revenue by region');

    // The first request has no prior query-chart snapshot: no block.
    const beforeRequest = await lastRequest(request);
    expect(systemTexts(beforeRequest).some(text => text.startsWith(CHART_DATA_HEADER))).toBe(false);

    await expect.poll(async () => {
      const snapshots = await (await request.get(`/api/v1/conversations/${conversationId}/widget-snapshots`)).json() as unknown[];
      return snapshots.length;
    }, { timeout: 30_000 }).toBe(1);

    const followUpRun = await send(page, 'Summarize the chart for the next turn.');
    await waitForRun(page, request, followUpRun.id);

    const followUp = await lastRequest(request);
    const block = systemTexts(followUp).find(text => text.startsWith(CHART_DATA_HEADER));
    expect(block).toBeTruthy();
    expect(block).toContain('chart=Revenue by region type=bar source=sales.csv rows=2 truncated=false');
    expect(block).toContain('region (text)');
    expect(block).toContain('revenue (number)');
    const sampleRows = block!.match(/^row \d+: /gm) ?? [];
    expect(sampleRows.length).toBeGreaterThan(0);
    expect(sampleRows.length).toBeLessThanOrEqual(3);
    await page.screenshot({ path: resolve(evidence007, 'computed-chart-data-source.png'), fullPage: true });

    // A conversation without query charts never grows the block.
    const secondChat = await newChat(page);
    await chooseModel(page, connection.name, 'chart-model');
    const inlineRun = await send(page, 'Show an inline chart with no query.');
    await waitForRun(page, request, inlineRun.id);
    const inlineFollowUpRun = await send(page, 'Follow up on the inline chart.');
    await waitForRun(page, request, inlineFollowUpRun.id);
    const inlineFollowUp = await lastRequest(request);
    expect(systemTexts(inlineFollowUp).some(text => text.startsWith(CHART_DATA_HEADER))).toBe(false);
    expect(secondChat).toBeTruthy();
  });

  test('a Chart inside a native ui surface writes a snapshot and survives reload without the attachment', async ({ page, request }) => {
    test.setTimeout(240_000);
    await mkdir(evidence007, { recursive: true });
    await request.post(`${mockRoot}/__test/reset`);
    await clearConversations(request);
    const { conversationId } = await prepareChat(page, request, {
      connectionName: `M007 ui chart mock ${Date.now()}`,
      model: 'ui-chart-model',
      theme: 'light'
    });

    await page.getByLabel('Attach files').setInputFiles({
      name: 'region-sales.csv',
      mimeType: 'text/plain',
      buffer: Buffer.from('month,region,revenue\n2026-01-01,West,12000\n2026-02-01,East,8000\n2026-03-01,West,3000\n')
    });
    await expect(page.locator('.attachment-chip')).toContainText('region-sales.csv');
    await send(page, 'Chart revenue by region in a native surface.');

    const chart = page.locator('.widget-chart .chart-view').last();
    await expect(chart.locator('.chart-svg')).toBeVisible({ timeout: 30_000 });
    await expect(chart.locator('.chart-title')).toHaveText('Fixture native revenue by region');

    let snapshots: Array<{ message_id: string; widget_id: string; row_count: number }> = [];
    await expect.poll(async () => {
      snapshots = await (await request.get(`/api/v1/conversations/${conversationId}/widget-snapshots`)).json();
      return snapshots.length;
    }, { timeout: 30_000 }).toBe(1);
    expect(snapshots[0].widget_id).toMatch(/^chart-[0-9a-f]{16}$/);
    expect(snapshots[0].row_count).toBe(2);
    await page.screenshot({ path: resolve(evidence007, 'a2ui-chart-snapshot.png'), fullPage: true });

    // Remove the attachment bytes from the page's reach. The stored snapshot
    // must make the chart render without a fetch.
    let attachmentRequests = 0;
    await page.route('**/api/v1/attachments/*', route => {
      attachmentRequests += 1;
      return route.fulfill({ status: 404, contentType: 'application/json', body: '{"code":"attachment_not_found"}' });
    });
    await page.reload();
    const replay = page.locator('.widget-chart .chart-view').last();
    await expect(replay.locator('.chart-svg')).toBeVisible({ timeout: 30_000 });
    await expect(replay.locator('.chart-title')).toHaveText('Fixture native revenue by region');
    await expect(replay).toContainText('Showing a saved local result.');
    expect(attachmentRequests).toBe(0);
    await page.screenshot({ path: resolve(evidence007, 'a2ui-chart-after-reload.png'), fullPage: true });
  });

  test('the model prompt catalog and chart types match the exported source lists', async ({ page, request }) => {
    test.setTimeout(120_000);
    await mkdir(evidence007, { recursive: true });
    await request.post(`${mockRoot}/__test/reset`);
    await clearConversations(request);
    await prepareChat(page, request, {
      connectionName: `M007 parity mock ${Date.now()}`,
      model: 'fixture-model',
      theme: 'light'
    });
    const run = await send(page, 'Parity check.');
    await waitForRun(page, request, run.id);

    const body = await lastRequest(request);
    const prompt = systemTexts(body).find(text => text.includes('optional in-chat charts'));
    expect(prompt).toBeTruthy();
    const catalogLine = prompt!.split('\n').find(line => line.startsWith('Catalog components:'));
    expect(catalogLine).toBeTruthy();
    for (const name of CATALOG_COMPONENT_NAMES) {
      expect(catalogLine, `catalog line is missing ${name}`).toContain(name);
    }
    const typesLine = prompt!.split('\n').find(line => line.startsWith('- Supported types:'));
    expect(typesLine).toBe(`- Supported types: ${CHART_TYPES.join(', ')}. No other type is supported.`);
  });

  test('a malformed chart offers Ask about this without creating a run', async ({ page, request }) => {
    test.setTimeout(150_000);
    await mkdir(evidence007, { recursive: true });
    await request.post(`${mockRoot}/__test/reset`);
    await clearConversations(request);
    const { conversationId } = await prepareChat(page, request, {
      connectionName: `M007 feedback mock ${Date.now()}`,
      model: 'chart-bad-model',
      theme: 'light'
    });
    const run = await send(page, 'Show a malformed chart safely.');
    await waitForRun(page, request, run.id);

    const broken = page.locator('.chart-view--error').last();
    await expect(broken).toBeVisible({ timeout: 20_000 });
    const before = await (await request.get(`/api/v1/conversations/${conversationId}`)).json() as { messages: unknown[] };
    const draftBefore = await page.locator('#message-draft').inputValue();

    await broken.getByRole('button', { name: 'Ask about this' }).click();
    const draft = await page.locator('#message-draft').inputValue();
    expect(draft.startsWith('The chart failed with:')).toBe(true);
    expect(draft).toContain('Please correct the chart.');
    expect(draftBefore.length === 0 || draft.startsWith(draftBefore)).toBe(true);
    await expect(page.locator('.streaming-message')).toHaveCount(0);
    const after = await (await request.get(`/api/v1/conversations/${conversationId}`)).json() as { messages: unknown[] };
    expect(after.messages.length).toBe(before.messages.length);
    await page.screenshot({ path: resolve(evidence007, 'chart-ask-about-this.png'), fullPage: true });
  });
});
