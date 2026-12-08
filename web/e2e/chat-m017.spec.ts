import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { mockProviderUrl } from './test-config';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/chat/017');
const screenshots = resolve(evidence, 'screenshots');

/**
 * The gate writes its own measurements, so the closure record cites numbers a
 * later run reproduces instead of numbers a human typed.
 */
const measurements: Record<string, unknown> = {};

test.afterAll(() => {
  mkdirSync(evidence, { recursive: true });
  writeFileSync(resolve(evidence, 'measurements.json'), JSON.stringify(measurements, null, 2) + '\n');
});

test.describe.configure({ mode: 'serial' });

test.beforeAll(() => {
  mkdirSync(screenshots, { recursive: true });
});

async function createConnection(request: APIRequestContext, name: string) {
  const created = await request.post('/api/v1/connections', {
    headers,
    data: { name, base_url: mockProviderUrl }
  });
  expect(created.status()).toBe(201);
  return await created.json() as { id: string; name: string };
}

async function newChat(page: Page, request: APIRequestContext) {
  await page.locator('.sidebar-primary').getByRole('button', { name: 'New chat', exact: true }).click();
  await expect(page).toHaveURL(/#\/chat$/);
  const created = await request.post('/api/v1/conversations', { headers, data: {} });
  expect(created.status()).toBe(201);
  const conversation = await created.json() as { id: string };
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
  const connections = picker.locator('.model-picker-connections button');
  await expect(connections.first()).toBeVisible();
  const connection = connections.filter({ hasText: connectionName }).first();
  if (await connection.count()) await connection.dispatchEvent('click');
  const option = picker.locator('.model-option').filter({ hasText: modelId }).first();
  await expect(option).toBeVisible({ timeout: 15_000 });
  await option.dispatchEvent('click');
  await expect(picker).toHaveCount(0);
}

/**
 * Chat M017: the owner reported that the new-chat and search controls in the
 * upper left were too large and that they slightly overlapped the button
 * underneath. The band is now one compact row, and the sticky band must clear
 * the first destination below it.
 */
test('the new-chat band is one compact row and clears the first destination', async ({ page, request }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto('/');
  await expect(page.locator('.app-sidebar')).toBeVisible();
  await request.delete('/api/v1/conversations/does-not-exist', { headers: { Origin: origin } }).catch(() => undefined);

  const band = (await page.locator('.sidebar-primary-band').boundingBox())!;
  const firstRow = (await page.locator('.sidebar-nav .nav-row').first().boundingBox())!;
  const newChat = (await page.locator('.sidebar-primary .btn').boundingBox())!;
  const search = (await page.locator('.sidebar-search').boundingBox())!;

  // One row, not two stacked full-width buttons.
  expect(Math.abs(newChat.y - search.y)).toBeLessThanOrEqual(1);
  expect(newChat.height).toBeLessThanOrEqual(34);
  expect(search.width).toBeLessThanOrEqual(34);
  expect(search.height).toBeLessThanOrEqual(34);
  expect(band.height).toBeLessThanOrEqual(60);

  // The band must not cover the first destination below it.
  expect(band.y + band.height).toBeLessThanOrEqual(firstRow.y + 1);

  // Both controls keep their accessible names.
  await expect(page.locator('.sidebar-primary').getByRole('button', { name: 'New chat', exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Search chats' })).toBeVisible();

  measurements.band = {
    height: Math.round(band.height),
    bottom: Math.round(band.y + band.height),
    firstRowTop: Math.round(firstRow.y),
    overlapWithFirstRow: Math.round(firstRow.y - (band.y + band.height))
  };
  measurements.newChat = { width: Math.round(newChat.width), height: Math.round(newChat.height) };
  measurements.search = { width: Math.round(search.width), height: Math.round(search.height) };

  await page.locator('.app-sidebar').screenshot({ path: resolve(screenshots, 'sidebar-band.png') });
});

test('the band controls work from the keyboard', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto('/');

  const search = page.getByRole('button', { name: 'Search chats' });
  await search.focus();
  await expect(search).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page.locator('#history-query')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.locator('#history-query')).toHaveCount(0);

  const newChat = page.locator('.sidebar-primary').getByRole('button', { name: 'New chat', exact: true });
  await newChat.focus();
  await expect(newChat).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(/#\/chat$/);
});

/**
 * Chat M017: the composer spent a full-size button on every row it drew. The
 * toolbar is now one 32-pixel row and the send button is a small up arrow.
 */
test('the composer spends one row on its toolbar and sends with an up arrow', async ({ page, request }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  const connection = await createConnection(request, 'M017 composer ' + Date.now());
  await page.goto('/');
  await newChat(page, request);
  await chooseModel(page, connection.name, 'fixture-model');

  const composer = (await page.locator('.composer').boundingBox())!;
  const textarea = (await page.locator('.composer-textarea').boundingBox())!;
  const toolbar = (await page.locator('.composer-toolbar').boundingBox())!;
  const send = (await page.locator('.send-button').boundingBox())!;

  expect(textarea.height).toBeLessThanOrEqual(34);
  expect(toolbar.height).toBeLessThanOrEqual(34);
  expect(send.width).toBeLessThanOrEqual(34);
  expect(send.height).toBeLessThanOrEqual(34);
  expect(composer.height).toBeLessThanOrEqual(90);

  // The send button is an up arrow, not a paper plane.
  const paths = await page.locator('.send-button svg path').evaluateAll(
    nodes => nodes.map(node => node.getAttribute('d') ?? '')
  );
  expect(paths.join(' ')).toContain('M12 19V5');
  await expect(page.getByRole('button', { name: 'Send message' })).toBeVisible();

  measurements.composer = { width: Math.round(composer.width), height: Math.round(composer.height) };
  measurements.textarea = { height: Math.round(textarea.height) };
  measurements.toolbar = { height: Math.round(toolbar.height) };
  measurements.send = { width: Math.round(send.width), height: Math.round(send.height) };

  await page.locator('.composer').screenshot({ path: resolve(screenshots, 'composer-compact.png') });
});

test('the composer still sends from the keyboard', async ({ page, request }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  const connection = await createConnection(request, 'M017 keyboard ' + Date.now());
  await page.goto('/');
  await newChat(page, request);
  await chooseModel(page, connection.name, 'fixture-model');

  await page.locator('#message-draft').focus();
  await page.keyboard.type('Keyboard send');
  await page.keyboard.press('Enter');
  await expect(page.locator('.message-list')).toContainText('streamed fixture', { timeout: 20_000 });
});

/**
 * Chat M017: the context dial counted KiB. It now counts tokens, which is the
 * unit a model context is reasoned in, and its accessible name carries the
 * visible value so the orb no longer trips label-content-name-mismatch.
 */
test('the context dial counts tokens and keeps its accessible name honest', async ({ page, request }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  const connection = await createConnection(request, 'M017 dial ' + Date.now());
  await page.goto('/');
  await newChat(page, request);
  await chooseModel(page, connection.name, 'fixture-model');

  // The dial only exists once a run has measured the context, so send a turn
  // first and let the fixture provider answer.
  await page.locator('#message-draft').fill('How much context does this use?');
  await page.keyboard.press('Enter');
  await expect(page.locator('.message-list')).toContainText('streamed fixture', { timeout: 30_000 });

  const orb = page.getByRole('button', { name: /Context usage:/ });
  await expect(orb).toBeVisible({ timeout: 20_000 });
  const name = (await orb.getAttribute('aria-label')) ?? '';
  expect(name).toMatch(/^Context usage: [0-9.]+k? \/ [0-9.]+k? tokens$/);
  const visible = ((await orb.textContent()) ?? '').trim();
  expect(visible).not.toContain('KiB');
  expect(visible).not.toBe('');
  expect(name).toContain(visible);

  await orb.hover();
  await expect(page.getByRole('tooltip')).toContainText(/tokens/);
  await expect(page.getByRole('tooltip')).not.toContainText(/KiB/);
  const tooltipText = ((await page.getByRole('tooltip').textContent()) ?? '').trim();
  await page.mouse.move(0, 0);
  measurements.orb = { accessibleName: name, visibleText: visible, tooltip: tooltipText };

  const results = await new AxeBuilder({ page })
    .include('.composer')
    .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
    .analyze();
  const serious = results.violations.filter(violation => violation.impact === 'critical' || violation.impact === 'serious');
  expect(serious.map(violation => violation.id)).toEqual([]);

  await page.locator('.context-orb').screenshot({ path: resolve(screenshots, 'context-orb-tokens.png') });
  await page.locator('.composer').screenshot({ path: resolve(screenshots, 'composer-with-dial.png') });
});

/**
 * Chat M017: the owner asked for the web-search icon to go, because web
 * search is on by default. The per-chat switch stays in the Instructions
 * panel and the global switch stays in Settings.
 */
test('the composer carries no web-search icon and the per-chat switch survives', async ({ page, request }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  const connection = await createConnection(request, 'M017 websearch ' + Date.now());
  await page.goto('/');
  await newChat(page, request);
  await chooseModel(page, connection.name, 'fixture-model');

  await expect(page.getByRole('button', { name: /web search for this conversation/ })).toHaveCount(0);
  await expect(page.locator('.web-toggle')).toHaveCount(0);

  await page.getByRole('button', { name: 'Instructions' }).click();
  const checkbox = page.getByRole('checkbox', { name: /Let the model search the web/ });
  await expect(checkbox).toBeVisible();
  await expect(checkbox).toBeChecked();
});
