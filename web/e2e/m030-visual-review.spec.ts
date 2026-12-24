import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Locator, type Page } from '@playwright/test';
import { mockProviderOrigin, mockProviderUrl } from './test-config';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/chat/030');
const screenshots = resolve(evidence, 'screenshots');
const fixtures = resolve(process.cwd(), 'e2e/fixtures/attachments');
const measurements: Record<string, any> = {};

function fixture(name: string): Buffer {
  return readFileSync(resolve(fixtures, name));
}

test.beforeAll(() => {
  mkdirSync(screenshots, { recursive: true });
});

test.afterAll(() => {
  mkdirSync(evidence, { recursive: true });
  writeFileSync(resolve(evidence, 'browser-measurements.json'), JSON.stringify(measurements, null, 2) + '\n');
});

test.describe.configure({ timeout: 120_000 });

const browserErrors: string[] = [];

test.beforeEach(({ page }) => {
  browserErrors.length = 0;
  page.on('pageerror', (error) => {
    browserErrors.push('pageerror: ' + error.message);
  });
  page.on('console', (message) => {
    if (message.type() === 'error') browserErrors.push('console: ' + message.text());
  });
});

test.afterEach(() => {
  expect(browserErrors, 'the browser must not log errors').toEqual([]);
});

async function waitForApp(page: Page) {
  await expect(page.locator('.app-shell')).toBeVisible();
  await expect(page.locator('.app-shell')).toHaveAttribute('aria-busy', 'false');
}

async function waitForSidebar(page: Page) {
  await waitForApp(page);
  await expect(page.locator('.app-sidebar')).toBeVisible();
}

async function navigate(page: Page, hash: string) {
  await page.evaluate((next) => {
    window.location.hash = next;
  }, hash);
}

async function createConnection(request: APIRequestContext, name: string) {
  const created = await request.post('/api/v1/connections', {
    headers,
    data: { name, base_url: mockProviderUrl }
  });
  expect(created.status()).toBe(201);
  return await created.json() as { id: string; name: string };
}

async function deleteAllConnections(request: APIRequestContext) {
  const current = await (await request.get('/api/v1/connections')).json() as Array<{ id: string }>;
  for (const connection of current) {
    await request.delete('/api/v1/connections/' + encodeURIComponent(connection.id), { headers: { Origin: origin } });
  }
}

async function createFolder(request: APIRequestContext, name: string) {
  const created = await request.post('/api/v1/folders', { headers, data: { name } });
  expect(created.status()).toBe(201);
  return await created.json() as { id: string; name: string };
}

async function deleteAllFolders(request: APIRequestContext) {
  const current = await (await request.get('/api/v1/folders')).json() as Array<{ id: string }>;
  for (const folder of current) {
    await request.delete('/api/v1/folders/' + encodeURIComponent(folder.id), { headers: { Origin: origin } });
  }
}

async function createConversation(request: APIRequestContext, folderId?: string) {
  const created = await request.post('/api/v1/conversations', {
    headers,
    data: folderId ? { folder_id: folderId } : {}
  });
  expect(created.status()).toBe(201);
  return await created.json() as { id: string };
}

async function createPage(request: APIRequestContext, title: string, body: string) {
  const created = await request.post('/api/v1/pages', { headers, data: { title, body_md: body } });
  expect([200, 201], 'the page must be created').toContain(created.status());
  const payload = await created.json() as { id?: string; page?: { id: string } };
  const id = payload.id ?? payload.page?.id;
  expect(id, 'the page response must carry an id').toBeTruthy();
  return id!;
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

async function discoverModels(page: Page, connectionName: string, count: number) {
  const card = page.locator('.connection-card', { hasText: connectionName });
  await expect(card).toBeVisible();
  await card.getByRole('button', { name: 'Test & discover', exact: true }).click();
  await expect(card.getByRole('button', { name: 'Models (' + count + ')', exact: true }))
    .toBeVisible({ timeout: 20_000 });
  return card;
}

async function labelStyle(label: Locator) {
  return await label.evaluate((element) => {
    const style = getComputedStyle(element);
    return {
      text: (element.textContent ?? '').trim(),
      textTransform: style.textTransform,
      letterSpacing: style.letterSpacing,
      fontWeight: style.fontWeight,
      fontSize: style.fontSize
    };
  });
}

async function codingLimitGeometry(page: Page) {
  return await page.locator('.deadline-controls').evaluate((container) => {
    const rect = (element: Element) => {
      const box = element.getBoundingClientRect();
      return { top: box.top, bottom: box.bottom, left: box.left, right: box.right, width: box.width, height: box.height };
    };
    const fields = Array.from(container.querySelectorAll('label.field')).map((field) => {
      const input = field.querySelector('input, select')!;
      return {
        label: (field.querySelector('span')?.textContent ?? '').trim(),
        field: rect(field),
        input: rect(input),
        inputClass: input.className
      };
    });
    const submit = container.querySelector('button.deadline-submit')!;
    const containerRect = rect(container);
    return {
      alignItems: getComputedStyle(container).alignItems,
      submitAlignSelf: getComputedStyle(submit).alignSelf,
      submit: rect(submit),
      container: containerRect,
      fields,
      documentOverflow: document.documentElement.scrollWidth > window.innerWidth + 1
    };
  });
}

function assertSameRowInputs(geometry: Awaited<ReturnType<typeof codingLimitGeometry>>) {
  let pairs = 0;
  for (let left = 0; left < geometry.fields.length; left += 1) {
    for (let right = left + 1; right < geometry.fields.length; right += 1) {
      const a = geometry.fields[left];
      const b = geometry.fields[right];
      const overlap = Math.min(a.field.bottom, b.field.bottom) - Math.max(a.field.top, b.field.top);
      if (overlap <= 4) continue;
      pairs += 1;
      expect(
        Math.abs(a.input.top - b.input.top),
        a.label + ' and ' + b.label + ' must share a top-aligned input row'
      ).toBeLessThanOrEqual(1);
    }
  }
  return pairs;
}

async function effectiveRowGeometry(row: Locator) {
  return await row.evaluate((element) => {
    const dt = element.querySelector('dt')!;
    const dd = element.querySelector('dd')!;
    const ddStyle = getComputedStyle(dd);
    const rowStyle = getComputedStyle(element);
    const dtBox = dt.getBoundingClientRect();
    const ddBox = dd.getBoundingClientRect();
    const rowBox = element.getBoundingClientRect();
    const dtRange = document.createRange();
    dtRange.selectNodeContents(dt);
    const dtRects = Array.from(dtRange.getClientRects()).map((rect) => ({
      left: rect.left, right: rect.right, top: rect.top, bottom: rect.bottom, width: rect.width, height: rect.height
    }));
    const walker = document.createTreeWalker(dd, NodeFilter.SHOW_TEXT);
    let tokenRects: Array<{ left: number; right: number; top: number; bottom: number; width: number; height: number }> = [];
    while (walker.nextNode()) {
      const node = walker.currentNode;
      const text = node.textContent ?? '';
      const index = text.indexOf('tokens');
      if (index < 0) continue;
      const range = document.createRange();
      range.setStart(node, index);
      range.setEnd(node, index + 'tokens'.length);
      tokenRects = Array.from(range.getClientRects()).map((rect) => ({
        left: rect.left, right: rect.right, top: rect.top, bottom: rect.bottom, width: rect.width, height: rect.height
      }));
      break;
    }
    return {
      rowDisplay: rowStyle.display,
      columns: rowStyle.gridTemplateColumns,
      dtText: (dt.textContent ?? '').trim(),
      ddText: (dd.textContent ?? '').trim(),
      dtRects,
      tokenRects,
      dtBox: { left: dtBox.left, right: dtBox.right, top: dtBox.top, bottom: dtBox.bottom, width: dtBox.width, height: dtBox.height },
      ddBox: { left: ddBox.left, right: ddBox.right, top: ddBox.top, bottom: ddBox.bottom, width: ddBox.width, height: ddBox.height },
      rowBox: { left: rowBox.left, right: rowBox.right, top: rowBox.top, bottom: rowBox.bottom, width: rowBox.width, height: rowBox.height },
      ddOverflowWrap: ddStyle.overflowWrap,
      ddWordBreak: ddStyle.wordBreak
    };
  });
}

async function assertEffectiveRow(page: Page, label: string) {
  const row = page.locator('.context-effective-row');
  await expect(row).toBeVisible({ timeout: 20_000 });
  await row.scrollIntoViewIfNeeded();
  const geometry = await effectiveRowGeometry(row);
  expect(geometry.dtText).toBe('Effective context');
  expect(geometry.ddText).toContain('tokens');
  expect(geometry.rowDisplay).toBe('grid');
  expect(geometry.columns.trim().split(/\s+/).length, 'the effective row must have one column').toBe(1);
  expect(geometry.dtRects.length, 'Effective context must stay on one line').toBe(1);
  expect(geometry.tokenRects.length, 'the word tokens must stay whole').toBe(1);
  expect(geometry.ddOverflowWrap).not.toBe('anywhere');
  expect(geometry.ddWordBreak).toBe('normal');
  expect(geometry.ddBox.width).toBeGreaterThanOrEqual(geometry.rowBox.width - 2);
  expect(geometry.ddBox.top).toBeGreaterThanOrEqual(geometry.dtBox.bottom - 1);
  measurements[label] = geometry;
  return geometry;
}

async function clearNotifications(request: APIRequestContext) {
  const notifications = await (await request.get('/api/v1/notifications?limit=200&offset=0')).json() as Array<{ id: string }>;
  for (const notification of notifications) {
    await request.delete('/api/v1/notifications/' + encodeURIComponent(notification.id), { headers: { Origin: origin } });
  }
}

async function clearScheduledTasks(request: APIRequestContext) {
  const tasks = await (await request.get('/api/v1/scheduled-tasks')).json() as Array<{ id: string }>;
  for (const task of tasks) {
    await request.delete('/api/v1/scheduled-tasks/' + encodeURIComponent(task.id), { headers: { Origin: origin } });
  }
}

async function cleanGeneratedAssets(request: APIRequestContext) {
  const live = await (await request.get('/api/v1/library/assets?origin=generated&limit=100')).json() as Array<{ id: string }>;
  for (const asset of live) {
    await request.delete('/api/v1/library/assets/' + encodeURIComponent(asset.id), { headers: { Origin: origin } });
  }
  const trashed = await (await request.get('/api/v1/library/assets?origin=generated&trashed=true&limit=100')).json() as Array<{ id: string }>;
  for (const asset of trashed) {
    await request.delete('/api/v1/library/assets/' + encodeURIComponent(asset.id) + '/purge', { headers: { Origin: origin } });
  }
}

test('sidebar labels use sentence case when empty and populated at desktop and phone', async ({ page, request }) => {
  await deleteAllFolders(request);
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/');
  await waitForSidebar(page);

  const emptyLabel = page.locator('.sidebar-projects-empty .sidebar-label');
  await expect(emptyLabel).toBeVisible();
  const empty = await labelStyle(emptyLabel);
  expect(empty.text).toBe('Projects');
  expect(empty.textTransform).toBe('none');
  expect(empty.letterSpacing).toBe('normal');
  expect(empty.fontWeight).toBe('700');
  await page.screenshot({ path: resolve(screenshots, '01-sidebar-empty-desktop.png'), animations: 'disabled' });

  const folder = await createFolder(request, 'M030 sidebar project');
  expect(folder.id).toBeTruthy();
  await page.reload();
  await waitForSidebar(page);

  const populatedLabel = page.locator('section[aria-label="Projects"] .sidebar-label button.sidebar-section-toggle');
  await expect(populatedLabel).toBeVisible();
  const populated = await labelStyle(populatedLabel);
  expect(populated.text).toContain('Projects');
  expect(populated.textTransform).toBe('none');
  expect(populated.letterSpacing).toBe('normal');
  expect(populated.fontWeight).toBe('700');
  measurements.sidebarLabels = { empty, populated };
  await page.screenshot({ path: resolve(screenshots, '02-sidebar-populated-desktop.png'), animations: 'disabled' });

  await page.setViewportSize({ width: 390, height: 844 });
  await waitForApp(page);
  await page.getByRole('button', { name: 'Open navigation' }).click();
  const drawer = page.locator('.drawer-content');
  await expect(drawer).toBeVisible();
  const drawerLabel = drawer.locator('section[aria-label="Projects"] .sidebar-label button.sidebar-section-toggle');
  await expect(drawerLabel).toBeVisible();
  const mobile = await labelStyle(drawerLabel);
  expect(mobile.text).toContain('Projects');
  expect(mobile.textTransform).toBe('none');
  expect(mobile.letterSpacing).toBe('normal');
  measurements.sidebarLabels.mobile = mobile;
  await page.screenshot({ path: resolve(screenshots, '03-sidebar-drawer-390.png'), animations: 'disabled' });
  await drawer.getByRole('button', { name: 'Close navigation' }).click();
});

test('Settings and Administration tabs wrap at 390 and Admin users scroll inside their wrapper', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/#/settings');
  await waitForApp(page);
  await expect(page.getByRole('heading', { name: 'Settings', exact: true })).toBeVisible();

  const settingsTabs = page.locator('.settings-tabs:not(.admin-tabs) [role="tab"]');
  await expect(settingsTabs).toHaveCount(7);
  const strip = page.locator('.settings-tabs:not(.admin-tabs)');
  const stripStyle = await strip.evaluate((element) => {
    const style = getComputedStyle(element);
    const box = element.getBoundingClientRect();
    const tabs = Array.from(element.querySelectorAll<HTMLElement>('[role="tab"]')).map((tab) => {
      const rect = tab.getBoundingClientRect();
      return { label: tab.textContent?.trim() ?? '', left: rect.left, right: rect.right, top: rect.top, bottom: rect.bottom };
    });
    return {
      flexWrap: style.flexWrap,
      overflowX: style.overflowX,
      whiteSpace: style.whiteSpace,
      scrollWidth: element.scrollWidth,
      clientWidth: element.clientWidth,
      box: { left: box.left, right: box.right, top: box.top, bottom: box.bottom },
      tabs
    };
  });
  expect(stripStyle.flexWrap).toBe('wrap');
  expect(stripStyle.overflowX).toBe('visible');
  expect(stripStyle.whiteSpace).toBe('normal');
  expect(stripStyle.scrollWidth).toBeLessThanOrEqual(stripStyle.clientWidth + 1);
  expect(new Set(stripStyle.tabs.map((tab) => Math.round(tab.top))).size).toBeGreaterThan(1);
  for (const tab of stripStyle.tabs) {
    expect(tab.left, tab.label + ' must start inside the phone').toBeGreaterThanOrEqual(0);
    expect(tab.right, tab.label + ' must end inside the phone').toBeLessThanOrEqual(390);
  }
  measurements.settingsTabs390 = stripStyle;

  for (const tab of stripStyle.tabs) {
    await strip.getByRole('tab', { name: tab.label, exact: true }).click();
    await expect(strip.getByRole('tab', { name: tab.label, exact: true })).toHaveAttribute('aria-selected', 'true');
    await expect(page.getByRole('tabpanel')).toHaveCount(1);
    await expect(page.getByRole('heading', { name: 'Settings', exact: true })).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth + 1)).toBe(false);
  }
  await page.screenshot({ path: resolve(screenshots, '04-settings-tabs-390.png'), animations: 'disabled' });

  await page.goto('/#/admin/users');
  await waitForApp(page);
  await expect(page.getByRole('heading', { name: 'Users', exact: true })).toBeVisible();
  const adminTabs = page.locator('.settings-tabs.admin-tabs [role="tab"]');
  await expect(adminTabs).toHaveCount(6);
  const adminStrip = await page.locator('.settings-tabs.admin-tabs').evaluate((element) => {
    const style = getComputedStyle(element);
    const tabs = Array.from(element.querySelectorAll<HTMLElement>('[role="tab"]')).map((tab) => {
      const rect = tab.getBoundingClientRect();
      return { label: tab.textContent?.trim() ?? '', left: rect.left, right: rect.right, top: rect.top };
    });
    return { flexWrap: style.flexWrap, overflowX: style.overflowX, tabs };
  });
  expect(adminStrip.flexWrap).toBe('wrap');
  expect(adminStrip.overflowX).toBe('visible');
  expect(new Set(adminStrip.tabs.map((tab) => Math.round(tab.top))).size).toBeGreaterThan(1);
  for (const tab of adminStrip.tabs) {
    expect(tab.left, tab.label + ' must start inside the phone').toBeGreaterThanOrEqual(0);
    expect(tab.right, tab.label + ' must end inside the phone').toBeLessThanOrEqual(390);
  }

  const tableScroll = page.locator('.admin-users-table-scroll');
  await expect(tableScroll).toBeVisible();
  const scrollBefore = await tableScroll.evaluate((element) => {
    const style = getComputedStyle(element);
    return { overflowX: style.overflowX, scrollWidth: element.scrollWidth, clientWidth: element.clientWidth, scrollLeft: element.scrollLeft };
  });
  expect(scrollBefore.overflowX).toBe('auto');
  expect(scrollBefore.scrollWidth).toBeGreaterThan(scrollBefore.clientWidth);
  const scrollAfter = await tableScroll.evaluate((element) => {
    element.scrollLeft = 80;
    return { scrollLeft: element.scrollLeft };
  });
  expect(scrollAfter.scrollLeft).toBeGreaterThan(0);
  expect(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth + 1)).toBe(false);
  measurements.adminUsers390 = { tabs: adminStrip, table: { ...scrollBefore, scrollLeftAfter: scrollAfter.scrollLeft } };
  await page.screenshot({ path: resolve(screenshots, '05-admin-users-390.png'), animations: 'disabled' });
});

test('coding limits align, capabilities filter beyond six rows, and Search shows the effective state', async ({ page, request }) => {
  await deleteAllConnections(request);
  const connection = await createConnection(request, 'M030 capability connection ' + Date.now());
  let eggsearchAvailable = false;
  await page.route('**/api/v1/integrations/eggsearch', async (route) => {
    const checkedAt = Date.now();
    await route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify({
        enabled: eggsearchAvailable,
        configured: true,
        message: eggsearchAvailable
          ? 'Web search is ready.'
          : 'Eggsearch is unavailable. Start it locally, then check again.',
        configuration_error: null,
        endpoint: new URL('/mcp', mockProviderUrl).toString(),
        server_name: eggsearchAvailable ? 'eggsearch-fixture' : null,
        server_version: eggsearchAvailable ? '0.4.5' : null,
        protocol: eggsearchAvailable ? '2025-03-26' : null,
        tools: eggsearchAvailable ? ['web_search', 'fetch'] : [],
        readiness: eggsearchAvailable ? 'ready' : 'unavailable',
        cache_age_ms: null,
        last_probe_ms: checkedAt,
        last_ok_at_ms: eggsearchAvailable ? checkedAt : null,
        last_error: eggsearchAvailable ? null : 'Eggsearch is unavailable.',
        providers: [],
        provider_status_error: 'Provider status is unavailable.'
      })
    });
  });
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/#/connections');
  await waitForApp(page);
  await expect(page.getByRole('heading', { name: 'Connections', exact: true })).toBeVisible();
  await discoverModels(page, connection.name, 70);

  await navigate(page, '/settings/data');
  await expect(page.getByRole('heading', { name: 'Settings', exact: true })).toBeVisible();
  await expect(page.locator('#capability-filter-count')).toHaveText('Showing 6 of 70 matching capabilities (70 total).');
  const capabilityRows = page.locator('.settings-row[id^="settings-row-attachment-capability-"]');
  await expect(capabilityRows).toHaveCount(6);
  await expect(page.locator('.settings-index')).toBeVisible();

  await page.getByRole('button', { name: 'Show all 70', exact: true }).click();
  await expect(capabilityRows).toHaveCount(70);
  await page.getByRole('button', { name: 'Show fewer', exact: true }).click();
  await expect(capabilityRows).toHaveCount(6);

  const filter = page.getByLabel('Filter capabilities');
  await filter.fill('page-refresh-model');
  await expect(page.locator('#capability-filter-count')).toHaveText('Showing 1 of 1 matching capabilities (70 total).');
  const matchingRow = page.locator('[id="settings-row-attachment-capability-' + connection.id + ':page-refresh-model"]');
  await expect(matchingRow).toBeVisible();
  await expect(page.locator('#capability-filter-count')).toContainText('70 total');
  const matchedCapabilityId = await matchingRow.getAttribute('id');
  await filter.fill('');
  await expect(page.locator('#capability-filter-count')).toHaveText('Showing 6 of 70 matching capabilities (70 total).');
  measurements.capabilities = { collapsedRows: 6, expandedRows: 70, matchedRow: matchedCapabilityId };
  await page.locator('.page-scroll').evaluate((element) => { element.scrollTop = 0; });
  await page.screenshot({ path: resolve(screenshots, '06-capabilities-desktop.png'), animations: 'disabled' });

  await navigate(page, '/settings/coding');
  await expect(page.getByRole('heading', { name: 'Settings', exact: true })).toBeVisible();
  await expect(page.locator('#settings-row-coding-runtime')).toBeVisible({ timeout: 20_000 });
  await expect(page.locator('.settings-index')).toHaveCount(0);
  await page.locator('.page-scroll').evaluate((element) => { element.scrollTop = 0; });
  const desktop = await codingLimitGeometry(page);
  expect(desktop.fields).toHaveLength(7);
  expect(desktop.alignItems).toBe('flex-start');
  expect(desktop.submitAlignSelf).toBe('flex-end');
  expect(desktop.documentOverflow).toBe(false);
  for (const field of desktop.fields) {
    expect(field.inputClass).toContain('input');
    expect(field.input.left).toBeGreaterThanOrEqual(0);
    expect(field.input.right).toBeLessThanOrEqual(1440);
  }
  const desktopPairs = assertSameRowInputs(desktop);
  expect(desktopPairs, 'desktop must render at least one pair of fields in the same row').toBeGreaterThan(0);
  measurements.codingLimits1440 = desktop;
  await page.screenshot({ path: resolve(screenshots, '07-coding-limits-desktop.png'), animations: 'disabled' });

  await page.setViewportSize({ width: 390, height: 844 });
  await expect(page.locator('#settings-row-coding-runtime')).toBeVisible();
  await page.locator('.deadline-controls').scrollIntoViewIfNeeded();
  const mobile = await codingLimitGeometry(page);
  expect(mobile.alignItems).toBe('flex-start');
  expect(mobile.submitAlignSelf).toBe('flex-end');
  expect(mobile.documentOverflow).toBe(false);
  expect(mobile.container.left).toBeGreaterThanOrEqual(0);
  expect(mobile.container.right).toBeLessThanOrEqual(390);
  for (const field of mobile.fields) {
    expect(field.input.left).toBeGreaterThanOrEqual(0);
    expect(field.input.right).toBeLessThanOrEqual(390);
  }
  assertSameRowInputs(mobile);
  measurements.codingLimits390 = mobile;
  await page.screenshot({ path: resolve(screenshots, '08-coding-limits-390.png'), animations: 'disabled' });

  await navigate(page, '/settings/search');
  await expect(page.getByRole('heading', { name: 'Settings', exact: true })).toBeVisible();
  const webSearchRow = page.locator('#settings-row-search-web-enabled');
  await expect(webSearchRow).toBeVisible();
  const webSearchState = webSearchRow.locator('.check-row span');
  await expect(webSearchState).toHaveText('On · service unavailable');
  await expect(webSearchRow).not.toContainText('Web search is disabled.');
  await page.screenshot({ path: resolve(screenshots, '09-search-status-390.png'), animations: 'disabled' });
  // A successful recheck turns the same preference into the available state.
  eggsearchAvailable = true;
  await page.getByRole('button', { name: 'Check again', exact: true }).click();
  await expect(webSearchState).toHaveText('On');
  await expect(page.locator('section[aria-labelledby="search-web-title"]')).toContainText('Web search is ready.');
});

test('the Scheduled editor uses styled fields, one native select arrow and no horizontal overflow at 390', async ({ page, request }) => {
  await clearScheduledTasks(request);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/#/scheduled');
  await waitForApp(page);
  await expect(page.getByRole('heading', { name: 'Scheduled', exact: true })).toBeVisible();
  const create = page.getByRole('button', { name: 'Create a task', exact: true });
  await expect(create).toBeVisible();
  await create.click();

  const editor = page.locator('.task-editor');
  await expect(editor).toBeVisible();
  const editorBox = await editor.boundingBox();
  expect(editorBox).not.toBeNull();
  expect(editorBox!.x).toBeGreaterThanOrEqual(0);
  expect(editorBox!.x + editorBox!.width).toBeLessThanOrEqual(390);
  await expect(page.locator('.task-select-wrap')).toHaveCount(0);

  const controls = await editor.evaluate((element) => {
    const visible = (node: Element) => {
      const style = getComputedStyle(node);
      const rect = node.getBoundingClientRect();
      return style.display !== 'none' && style.visibility !== 'hidden' && rect.width > 0 && rect.height > 0;
    };
    const selectFields = Array.from(element.querySelectorAll('select.select')).map((select) => {
      const style = getComputedStyle(select);
      return {
        className: select.className,
        hasManualChevron: Boolean(select.parentElement?.querySelector('svg')),
        borderTopWidth: style.borderTopWidth,
        borderRadius: style.borderRadius,
        height: select.getBoundingClientRect().height
      };
    });
    const all = Array.from(element.querySelectorAll('input:not([type="checkbox"]), select, textarea'))
      .filter(visible)
      .map((control) => ({
        tag: control.tagName.toLowerCase(),
        className: control.className,
        styled: control.classList.contains('input') || control.classList.contains('select') || control.classList.contains('textarea')
      }));
    const body = element.querySelector('.task-editor-body')!;
    const fields = Array.from(element.querySelectorAll('.task-editor-body .field')).filter(visible).map((field) => {
      const rect = field.getBoundingClientRect();
      return { left: rect.left, right: rect.right, top: rect.top, bottom: rect.bottom };
    });
    const editorBox = element.getBoundingClientRect();
    const bodyRect = body.getBoundingClientRect();
    const footer = element.querySelector('.task-editor-footer')!;
    const footerRect = footer.getBoundingClientRect();
    return {
      selectFields,
      all,
      fields,
      editor: { left: editorBox.left, right: editorBox.right, top: editorBox.top, bottom: editorBox.bottom },
      body: { scrollWidth: body.scrollWidth, clientWidth: body.clientWidth, scrollHeight: body.scrollHeight, clientHeight: body.clientHeight },
      footer: { left: footerRect.left, right: footerRect.right, top: footerRect.top, bottom: footerRect.bottom, text: (footer.textContent ?? '').trim() }
    };
  });
  expect(controls.selectFields.length).toBeGreaterThan(0);
  for (const select of controls.selectFields) {
    expect(select.className).toContain('select');
    expect(select.hasManualChevron, 'the select must not paint a second manual chevron').toBe(false);
    expect(select.borderTopWidth).not.toBe('0px');
    expect(select.height).toBeGreaterThanOrEqual(30);
  }
  expect(controls.all.length).toBeGreaterThan(0);
  for (const control of controls.all) {
    expect(control.styled, control.tag + ' must use the shared field class').toBe(true);
  }
  for (const field of controls.fields) {
    expect(field.left).toBeGreaterThanOrEqual(0);
    expect(field.right).toBeLessThanOrEqual(390);
  }
  expect(controls.body.scrollWidth).toBeLessThanOrEqual(controls.body.clientWidth + 1);
  expect(controls.editor.right).toBeLessThanOrEqual(390);
  await expect(page.locator('.task-editor-body .task-select-wrap')).toHaveCount(0);
  expect(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth + 1)).toBe(false);
  measurements.scheduledEditor390 = controls;
  await page.screenshot({ path: resolve(screenshots, '10-scheduled-editor-390.png'), animations: 'disabled' });

  await editor.getByRole('button', { name: 'Cancel', exact: true }).click();
  await expect(editor).toHaveCount(0);
  const tasks = await (await request.get('/api/v1/scheduled-tasks')).json() as Array<{ id: string }>;
  expect(tasks).toHaveLength(0);
});

test('the page editor constrains a headingless body, wraps a long title, opens revisions and cancels archive in the shared dialog', async ({ page, request }) => {
  const longTitle = 'M030 ' + 'LongWordWithoutSpaces'.repeat(7);
  const id = await createPage(request, longTitle, 'A short headingless body paragraph for M030 width measurement.');
  const encoded = encodeURIComponent(id);
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/#/space/pages/' + encoded);
  await waitForApp(page);
  await expect(page.locator('.space-editor')).toBeVisible({ timeout: 20_000 });
  const title = page.locator('#space-page-title');
  await expect(title).toHaveValue(longTitle);
  await expect(page.locator('.space-document > .page-blocks')).toBeVisible();

  const desktopMeasure = await page.evaluate(() => {
    const title = document.querySelector('#space-page-title') as HTMLTextAreaElement;
    const body = document.querySelector('.space-document > .page-blocks')!;
    const documentPane = document.querySelector('.space-document')!;
    const titleBox = title.getBoundingClientRect();
    const bodyBox = body.getBoundingClientRect();
    const docBox = documentPane.getBoundingClientRect();
    return {
      titleTag: title.tagName,
      titleLeft: titleBox.left,
      titleRight: titleBox.right,
      titleWidth: titleBox.width,
      bodyLeft: bodyBox.left,
      bodyRight: bodyBox.right,
      bodyWidth: bodyBox.width,
      docWidth: docBox.width,
      docOverflowX: documentPane.scrollWidth > documentPane.clientWidth + 1,
      value: title.value
    };
  });
  expect(desktopMeasure.titleTag).toBe('TEXTAREA');
  expect(desktopMeasure.value).toBe(longTitle);
  expect(desktopMeasure.bodyWidth).toBeLessThanOrEqual(673);
  expect(desktopMeasure.bodyWidth).toBeGreaterThan(500);
  expect(Math.abs(desktopMeasure.titleWidth - desktopMeasure.bodyWidth)).toBeLessThanOrEqual(1);
  expect(Math.abs(desktopMeasure.titleLeft - desktopMeasure.bodyLeft)).toBeLessThanOrEqual(1);
  expect(desktopMeasure.docOverflowX).toBe(false);
  measurements.pageDiscourseDesktop = desktopMeasure;
  await page.screenshot({ path: resolve(screenshots, '11-page-headingless-desktop.png'), animations: 'disabled' });

  await title.focus();
  await page.keyboard.press('Enter');
  await expect(title).toHaveValue(longTitle);
  await page.getByRole('button', { name: 'Details', exact: true }).click();
  const details = page.locator('.space-details');
  await expect(details).toBeVisible();
  await expect(details).toHaveAttribute('aria-label', 'Page details');
  const refresh = details.locator('.page-refresh');
  await expect(refresh).toContainText('Last refreshed:');
  await expect(refresh).toContainText('Last outcome:');
  await expect(details).not.toContainText('page API');
  await expect(details.locator('.page-refresh-note')).toHaveText(
    'Scheduled refresh depends on the global refresh switch. A server refusal is shown above; this control never reports a refused task as scheduled. Existing scheduled-task status is managed separately.'
  );
  await page.screenshot({ path: resolve(screenshots, '12-page-details-desktop.png'), animations: 'disabled' });
  await details.getByRole('button', { name: 'Close', exact: true }).click();
  await expect(details).toHaveCount(0);

  await page.getByRole('button', { name: 'More page actions' }).click();
  await page.getByRole('menuitem', { name: 'Revisions', exact: true }).click();
  await expect(details).toBeVisible();
  await expect(page.locator('#space-revisions-title')).toHaveText('Revisions');
  await expect(page.locator('.space-revision-list li').first()).toBeVisible({ timeout: 20_000 });
  await expect(details).not.toContainText('Loading revisions…');
  expect(await page.locator('.space-revision-list li').count()).toBeGreaterThanOrEqual(1);
  await page.screenshot({ path: resolve(screenshots, '13-page-revisions-desktop.png'), animations: 'disabled' });
  await details.getByRole('button', { name: 'Close', exact: true }).click();
  await expect(details).toHaveCount(0);

  const browserDialogs: string[] = [];
  page.on('dialog', (dialog) => {
    browserDialogs.push(dialog.type());
    void dialog.dismiss();
  });
  await page.getByRole('button', { name: 'More page actions' }).click();
  await page.getByRole('menuitem', { name: 'Archive', exact: true }).click();
  const confirm = page.locator('.dialog-content');
  await expect(confirm).toBeVisible();
  await expect(confirm.locator('.dialog-title')).toHaveText('Archive page?');
  await expect(confirm.locator('.dialog-description')).toHaveText('Archive this page and all of its subpages?');
  await expect(confirm.getByRole('button', { name: 'Archive page', exact: true })).toBeVisible();
  expect(browserDialogs, 'Archive must not open a browser confirm dialog').toEqual([]);
  await page.screenshot({ path: resolve(screenshots, '14-page-archive-dialog-desktop.png'), animations: 'disabled' });
  await confirm.getByRole('button', { name: 'Cancel', exact: true }).click();
  await expect(confirm).toHaveCount(0);
  await expect(page).toHaveURL(new RegExp('#/space/pages/' + encoded.replace(/[.*+?^${}()|[\]\\]/g, '\\$&') + '$'));
  await expect(page.locator('#space-page-title')).toHaveValue(longTitle);
  const pageResponse = await request.get('/api/v1/pages/' + encoded);
  if (pageResponse.ok()) {
    const pagePayload = await pageResponse.json() as { archived_at_ms?: number | null; page?: { archived_at_ms?: number | null } };
    const archived = pagePayload.page?.archived_at_ms ?? pagePayload.archived_at_ms ?? null;
    expect(archived, 'cancelling Archive must leave the page live').toBeNull();
  }

  await page.setViewportSize({ width: 390, height: 844 });
  await expect(page.locator('.space-editor')).toBeVisible();
  await page.waitForTimeout(120);
  const mobileMeasure = await page.evaluate(() => {
    const title = document.querySelector('#space-page-title') as HTMLTextAreaElement;
    const body = document.querySelector('.space-document > .page-blocks')!;
    const head = document.querySelector('.space-editor-head')!;
    const formatBar = document.querySelector('.page-format-bar')!;
    const save = document.querySelector('.space-editor-save')!;
    const saveButton = save.querySelector('button.btn--primary')!;
    const box = (element: Element) => {
      const rect = element.getBoundingClientRect();
      return { left: rect.left, right: rect.right, top: rect.top, bottom: rect.bottom, width: rect.width, height: rect.height };
    };
    const titleStyle = getComputedStyle(title);
    const headStyle = getComputedStyle(head);
    const saveStyle = getComputedStyle(save);
    const formatStyle = getComputedStyle(formatBar);
    const titleBox = box(title);
    const bodyBox = box(body);
    return {
      titleBox,
      bodyBox,
      titleValue: title.value,
      titleLineHeight: parseFloat(titleStyle.lineHeight),
      titleClientHeight: title.clientHeight,
      titleScrollHeight: title.scrollHeight,
      titleOverflowWrap: titleStyle.overflowWrap,
      titleRows: title.rows,
      headDisplay: headStyle.display,
      headColumns: headStyle.gridTemplateColumns,
      formatBox: box(formatBar),
      formatOverflowX: formatStyle.overflowX,
      formatScrollWidth: formatBar.scrollWidth,
      formatClientWidth: formatBar.clientWidth,
      saveBox: box(save),
      saveButtonBox: box(saveButton),
      saveJustifySelf: saveStyle.justifySelf,
      saveFlexWrap: saveStyle.flexWrap,
      documentOverflow: document.documentElement.scrollWidth > window.innerWidth + 1
    };
  });
  expect(mobileMeasure.titleValue).toBe(longTitle);
  expect(mobileMeasure.titleValue.includes('\n')).toBe(false);
  expect(mobileMeasure.titleOverflowWrap).toBe('anywhere');
  expect(mobileMeasure.titleRows).toBe(1);
  expect(mobileMeasure.titleScrollHeight).toBeLessThanOrEqual(mobileMeasure.titleClientHeight + 1);
  expect(mobileMeasure.titleClientHeight).toBeGreaterThan(mobileMeasure.titleLineHeight * 1.5);
  expect(mobileMeasure.titleBox.left).toBeGreaterThanOrEqual(0);
  expect(mobileMeasure.titleBox.right).toBeLessThanOrEqual(390);
  expect(Math.abs(mobileMeasure.titleBox.left - mobileMeasure.bodyBox.left)).toBeLessThanOrEqual(1);
  expect(Math.abs(mobileMeasure.titleBox.right - mobileMeasure.bodyBox.right)).toBeLessThanOrEqual(1);
  expect(mobileMeasure.headDisplay).toBe('grid');
  expect(mobileMeasure.headColumns.trim().split(/\s+/).length).toBe(1);
  expect(mobileMeasure.formatOverflowX).toBe('auto');
  expect(mobileMeasure.formatBox.left).toBeGreaterThanOrEqual(0);
  expect(mobileMeasure.formatBox.right).toBeLessThanOrEqual(390);
  expect(mobileMeasure.saveBox.left).toBeGreaterThanOrEqual(0);
  expect(mobileMeasure.saveBox.right).toBeLessThanOrEqual(390);
  expect(mobileMeasure.saveButtonBox.right).toBeLessThanOrEqual(390);
  expect(mobileMeasure.saveBox.top).toBeGreaterThanOrEqual(mobileMeasure.formatBox.bottom - 1);
  expect(mobileMeasure.saveJustifySelf).toBe('end');
  expect(mobileMeasure.saveFlexWrap).toBe('nowrap');
  expect(mobileMeasure.documentOverflow).toBe(false);
  measurements.pageDesktop390 = mobileMeasure;
  await page.screenshot({ path: resolve(screenshots, '15-page-editor-390.png'), animations: 'disabled' });

  await page.getByRole('button', { name: 'Details', exact: true }).click();
  await expect(page.locator('.space-details')).toBeVisible();
  await expect(page.locator('.space-details .page-refresh-note')).toContainText('never reports a refused task as scheduled');
  await page.screenshot({ path: resolve(screenshots, '16-page-details-390.png'), animations: 'disabled' });
  await page.locator('.space-details').getByRole('button', { name: 'Close', exact: true }).click();
});

test('a default model reaches the open chat, survives reload, and the context panel is clean; memory settings reveal the project row', async ({ page, request }) => {
  await deleteAllConnections(request);
  await deleteAllFolders(request);
  const connection = await createConnection(request, 'M030 default connection ' + Date.now());
  const folder = await createFolder(request, 'M030 memory project ' + Date.now());
  const conversation = await createConversation(request, folder.id);

  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/#/connections');
  await waitForApp(page);
  const card = await discoverModels(page, connection.name, 70);
  await expect(card.locator('.connection-badges .badge')).toContainText('Keyless');
  await expect(card.locator('.connection-badges .badge--danger')).toHaveCount(0);
  await expect(card).not.toContainText('No key');
  await page.screenshot({ path: resolve(screenshots, '17-connections-keyless-desktop.png'), animations: 'disabled' });

  await navigate(page, '/chat/' + encodeURIComponent(conversation.id));
  await expect(page.locator('.chat-header')).toBeVisible({ timeout: 30_000 });
  await chooseModel(page, connection.name, 'fixture-model');
  await expect(page.locator('.model-picker-trigger')).toHaveAttribute('aria-label', 'Choose model: fixture-model');

  await navigate(page, '/connections');
  await expect(page.getByRole('heading', { name: 'Connections', exact: true })).toBeVisible();
  const cardAgain = page.locator('.connection-card', { hasText: connection.name });
  await cardAgain.getByRole('button', { name: 'Models (70)', exact: true }).click();
  const browser = cardAgain.locator('.model-browser');
  await expect(browser).toBeVisible();
  const row = browser.locator('.model-row', { hasText: 'text-meta-model' }).first();
  await expect(row).toBeVisible();
  await row.getByRole('button', { name: 'Set default', exact: true }).click();
  await expect(row.getByRole('button', { name: 'Default', exact: true })).toHaveAttribute('aria-pressed', 'true');

  await navigate(page, '/chat/' + encodeURIComponent(conversation.id));
  await expect(page.locator('.chat-header')).toBeVisible({ timeout: 30_000 });
  await expect(page.locator('.model-picker-trigger')).toHaveAttribute('aria-label', 'Choose model: text-meta-model');
  await page.screenshot({ path: resolve(screenshots, '18-chat-default-model-desktop.png'), animations: 'disabled' });

  await page.reload();
  await expect(page.locator('.chat-header')).toBeVisible({ timeout: 30_000 });
  await expect(page.locator('.model-picker-trigger')).toHaveAttribute('aria-label', 'Choose model: text-meta-model');

  await page.locator('#message-draft').fill('M030 context panel and effective context check');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect(page.getByText('Response complete.', { exact: true })).toBeVisible({ timeout: 30_000 });
  const assistant = page.locator('.message--assistant').last();
  await expect(assistant).toBeVisible();
  const actions = assistant.locator('.message-actions');
  await expect(actions.getByRole('button', { name: 'Copy response', exact: true })).toBeVisible();
  await expect(actions.getByRole('button', { name: 'Save as page', exact: true })).toBeVisible();
  await expect(actions.getByRole('button', { name: 'Response actions', exact: true })).toBeVisible();
  await expect(actions.getByRole('button', { name: 'Read aloud', exact: true })).toHaveCount(0);
  await expect(assistant).not.toContainText('Read aloud');

  await page.getByRole('button', { name: 'Details', exact: true }).click();
  const panel = page.locator('.context-panel');
  await expect(panel).toBeVisible();
  await expect(panel).toHaveAttribute('aria-label', 'Conversation context');
  await expect(panel).not.toContainText('Inheritance');
  const memory = panel.locator('.context-memory-policy', { hasText: 'Project memory' });
  await expect(memory).toHaveCount(1);
  await expect(memory.locator('dt').filter({ hasText: /^Mode$/ })).toHaveCount(1);
  await expect(memory.locator('.hint').filter({ hasText: 'Global memory is never written from a project chat.' })).toHaveCount(1);
  await assertEffectiveRow(page, 'contextEffective1440');
  await page.screenshot({ path: resolve(screenshots, '19-chat-details-desktop.png'), animations: 'disabled' });

  await page.setViewportSize({ width: 390, height: 844 });
  await expect(panel).toBeVisible();
  await assertEffectiveRow(page, 'contextEffective390');
  await page.screenshot({ path: resolve(screenshots, '20-chat-details-390.png'), animations: 'disabled' });

  await memory.getByRole('button', { name: 'Open project memory settings', exact: true }).click();
  await expect(page).toHaveURL(/#\/settings\/memory$/);
  const projectRow = page.locator('#memory-project-' + folder.id);
  await expect(projectRow).toBeVisible({ timeout: 20_000 });
  await expect.poll(() => page.evaluate((target) => document.activeElement?.id === target, 'memory-project-' + folder.id), { timeout: 10_000 }).toBe(true);
  const rowBox = await projectRow.boundingBox();
  expect(rowBox).not.toBeNull();
  expect(rowBox!.y).toBeGreaterThanOrEqual(0);
  expect(rowBox!.y).toBeLessThan(844);
  await expect(page.locator('.context-panel')).toHaveCount(0);
  await page.screenshot({ path: resolve(screenshots, '21-memory-settings-focused-390.png'), animations: 'disabled' });
});

test('Library direct uploads say Not from a chat while a generated asset with a deleted source says Source chat deleted; notifications empty has no Mark all read', async ({ page, request }) => {
  test.setTimeout(180_000);
  await page.setViewportSize({ width: 1440, height: 900 });
  const directName = 'm030-direct-' + Date.now() + '.md';
  await page.goto('/#/library');
  await waitForApp(page);
  await expect(page.getByRole('heading', { name: 'Library', exact: true })).toBeVisible();
  await page.getByLabel('Upload to Library').setInputFiles([
    { name: directName, mimeType: 'text/markdown', buffer: fixture('notes.md') }
  ]);
  const directCard = page.locator('.library-card', { hasText: directName });
  await expect(directCard).toBeVisible({ timeout: 30_000 });
  await directCard.locator('.library-card-open').click();
  const directDetail = page.locator('.library-detail');
  await expect(directDetail).toBeVisible();
  await expect(directDetail).toContainText(directName);
  await expect(directDetail.getByText('Not from a chat', { exact: true })).toBeVisible();
  await expect(directDetail.getByText('Source chat deleted', { exact: true })).toHaveCount(0);
  await page.screenshot({ path: resolve(screenshots, '22-library-direct-upload-desktop.png'), animations: 'disabled' });
  await page.keyboard.press('Escape');
  await expect(directDetail).toHaveCount(0);

  await cleanGeneratedAssets(request);
  await deleteAllConnections(request);
  await request.post(mockProviderOrigin + '/__test/reset');
  const connection = await createConnection(request, 'M030 library research ' + Date.now());
  await page.goto('/#/connections');
  await page.reload();
  await waitForApp(page);
  await discoverModels(page, connection.name, 70);
  const conversation = await createConversation(request);
  await page.goto('/#/chat/' + encodeURIComponent(conversation.id));
  await expect(page.locator('.chat-header')).toBeVisible({ timeout: 30_000 });
  await chooseModel(page, connection.name, 'fixture-model');
  await page.locator('#message-draft').fill('@deepresearch Compare fixture M030 library report sources');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect(page.locator('.message--assistant .research-paper-card')).toContainText('Fixture Academic Research Report', { timeout: 90_000 });

  const latest = await (await request.get('/api/v1/conversations/' + encodeURIComponent(conversation.id) + '/latest-run')).json() as { id: string };
  const generated = await (await request.get('/api/v1/library/assets?origin=generated&limit=100')).json() as Array<{
    id: string;
    title: string;
    kind: string;
    origin: string;
    source_conversation_id: string | null;
    source_run_id: string | null;
  }>;
  const mine = generated.filter((asset) => asset.source_run_id === latest.id);
  expect(mine.length).toBeGreaterThanOrEqual(1);
  const pdf = mine.find((asset) => asset.kind === 'pdf') ?? mine[0];
  expect(pdf.origin).toBe('generated');
  expect(pdf.source_conversation_id).toBe(conversation.id);

  const deleted = await request.delete('/api/v1/conversations/' + encodeURIComponent(conversation.id), { headers: { Origin: origin } });
  expect(deleted.status()).toBe(204);
  const after = await (await request.get('/api/v1/library/assets/' + encodeURIComponent(pdf.id))).json() as {
    origin: string;
    source_conversation_id: string | null;
    source_message_id: string | null;
    source_run_id: string | null;
  };
  expect(after.origin).toBe('generated');
  expect(after.source_conversation_id).toBeNull();

  await page.goto('/#/library');
  await waitForApp(page);
  await expect(page.getByRole('heading', { name: 'Library', exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Generated', exact: true }).click();
  const generatedCard = page.locator('.library-card', { hasText: pdf.title }).first();
  await expect(generatedCard).toBeVisible({ timeout: 20_000 });
  await generatedCard.locator('.library-card-open').click();
  const detail = page.locator('.library-detail');
  await expect(detail).toBeVisible();
  await expect(detail).toContainText(pdf.title);
  await expect(detail).toContainText('Generated');
  await expect(detail.getByText('Source chat deleted', { exact: true })).toBeVisible();
  await expect(detail.getByText('Not from a chat', { exact: true })).toHaveCount(0);
  await page.screenshot({ path: resolve(screenshots, '23-library-deleted-chat-desktop.png'), animations: 'disabled' });
  await page.keyboard.press('Escape');
  await expect(detail).toHaveCount(0);

  await clearNotifications(request);
  await page.goto('/');
  await waitForSidebar(page);
  await page.locator('.bell-nav').click();
  const popover = page.locator('.bell-popover');
  await expect(popover).toBeVisible();
  await expect(popover).toHaveAttribute('aria-label', 'Notifications');
  await expect(popover.locator('.bell-empty')).toHaveText(
    'No notifications yet. A scheduled task reports here when it has something to say.'
  );
  await expect(popover.getByRole('button', { name: 'Mark all read', exact: true })).toHaveCount(0);
  measurements.notifications = { emptyText: (await popover.locator('.bell-empty').textContent())?.trim() ?? '', markAllReadButtons: 0 };
  await page.screenshot({ path: resolve(screenshots, '24-notifications-empty-desktop.png'), animations: 'disabled' });
  await page.keyboard.press('Escape');
  await expect(popover).toHaveCount(0);
});
