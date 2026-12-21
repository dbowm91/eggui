import { spawn } from 'node:child_process';
import { createServer, type AddressInfo } from 'node:net';
import { mkdir, mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { resolve } from 'node:path';
import AxeBuilder from '@axe-core/playwright';
import { expect, request as playwrightRequest, test, type BrowserName, type Page } from '@playwright/test';
import { ADMIN_PASSWORD, ADMIN_USERNAME, SESSION_COOKIE, sessionCookie } from './auth';
import { mockProviderUrl } from './test-config';

const evidenceDir = resolve(tmpdir(), 'eggui-m010-evidence');
const viewports = [
  { width: 390, height: 844 },
  { width: 768, height: 1024 },
  { width: 1440, height: 900 }
];
const routes: Array<{ path: string; current: string | null }> = [
  { path: '/chat', current: null },
  { path: '/connections', current: null },
  { path: '/settings', current: 'Settings' },
  { path: '/settings/tools', current: 'Settings' },
  { path: '/library', current: 'Library' },
  { path: '/scheduled', current: 'Scheduled' },
  { path: '/agents', current: 'Agents' },
  { path: '/groups', current: 'Agents' },
  { path: '/queue', current: 'Owner queue' },
  { path: '/project/m010-missing-project', current: null }
];

async function expectNoHorizontalOverflow(page: Page) {
  const dimensions = await page.evaluate(() => {
    const scroll = document.querySelector<HTMLElement>('.page-scroll');
    const rightEdge = scroll?.getBoundingClientRect().right ?? 0;
    const overflowingElements = scroll
      ? Array.from(scroll.querySelectorAll<HTMLElement>('*'))
        .filter(element => element.getBoundingClientRect().right > rightEdge + 1)
        .slice(0, 20)
        .map(element => ({
          tag: element.tagName.toLowerCase(),
          id: element.id || null,
          className: typeof element.className === 'string' ? element.className : null,
          text: (element.textContent ?? '').trim().slice(0, 60),
          right: Math.round(element.getBoundingClientRect().right),
          width: Math.round(element.getBoundingClientRect().width),
          scrollWidth: element.scrollWidth,
          clientWidth: element.clientWidth
        }))
      : [];
    return {
      viewport: window.innerWidth,
      document: Math.max(document.documentElement.scrollWidth, document.body.scrollWidth),
      pageClient: scroll?.clientWidth ?? 0,
      pageScroll: scroll?.scrollWidth ?? 0,
      overflowingElements
    };
  });
  expect(dimensions.document, JSON.stringify(dimensions)).toBeLessThanOrEqual(dimensions.viewport);
  if (dimensions.pageClient) expect(dimensions.pageScroll, JSON.stringify(dimensions)).toBeLessThanOrEqual(dimensions.pageClient);
}

async function expectVisibleTextAtLeast12px(page: Page) {
  const smallText = await page.evaluate(() => {
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    const offenders: Array<{ text: string; fontSize: string }> = [];
    while (walker.nextNode()) {
      const node = walker.currentNode;
      const text = node.textContent?.trim() ?? '';
      const element = node.parentElement;
      if (!text || !element || element.closest('[hidden], [aria-hidden="true"], .sr-only, svg, script, style')) continue;
      const style = getComputedStyle(element);
      if (style.display === 'none' || style.visibility === 'hidden' || Number(style.opacity) === 0) continue;
      const size = Number.parseFloat(style.fontSize);
      if (Number.isFinite(size) && size < 12) offenders.push({ text: text.slice(0, 70), fontSize: style.fontSize });
    }
    return offenders;
  });
  expect(smallText, JSON.stringify(smallText)).toEqual([]);
}

const PLAYWRIGHT_SCREENSHOT_STYLE_ERROR = "Refused to apply a stylesheet because its hash, its nonce, or 'unsafe-inline' does not appear in the style-src directive of the Content Security Policy.";
let screenshotInFlight = false;

async function takeEvidenceScreenshot(page: Page, options: Parameters<Page['screenshot']>[0]) {
  // Playwright's WebKit screenshotter injects an empty <style> to synchronize animations.
  // The app CSP correctly blocks it, so ignore only that harness-induced message while the
  // screenshot is in flight; application CSP errors and all page errors still fail.
  screenshotInFlight = true;
  try {
    await page.screenshot(options);
  } finally {
    screenshotInFlight = false;
  }
}

async function expectAxe(page: Page) {
  const result = await new AxeBuilder({ page })
    .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
    .analyze();
  const violations = result.violations.map(item => ({ id: item.id, impact: item.impact, help: item.help, nodes: item.nodes.map(node => node.target) }));
  expect(violations, JSON.stringify(violations, null, 2)).toEqual([]);
}

async function freePort(): Promise<number> {
  const server = createServer();
  await new Promise<void>((resolveListen, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', resolveListen);
  });
  const port = (server.address() as AddressInfo).port;
  await new Promise<void>((resolveClose, reject) => server.close(error => error ? reject(error) : resolveClose()));
  return port;
}

async function waitForFreshServer(url: string) {
  await expect.poll(async () => {
    try {
      const response = await fetch(url);
      return response.status;
    } catch {
      return 0;
    }
  }, { timeout: 30_000, intervals: [250, 500, 1000] }).toBe(200);
}

async function waitForRoute(page: Page) {
  await expect(page.locator('.routed-page-host')).toBeVisible();
  await expect(page.locator('.route-loading')).toHaveCount(0);
  await expect(page.locator('.route-load-error')).toHaveCount(0);
}

test('responsive routes, Settings disclosures, visible type, nav semantics, and full-page axe', async ({ page, browserName }) => {
  test.setTimeout(240_000);
  const runtimeErrors: string[] = [];
  const initialRequests: string[] = [];
  page.on('pageerror', error => runtimeErrors.push(error.message));
  page.on('console', message => {
    if (message.type() !== 'error') return;
    if (screenshotInFlight && message.text() === PLAYWRIGHT_SCREENSHOT_STYLE_ERROR) return;
    runtimeErrors.push(message.text());
  });
  page.on('request', request => initialRequests.push(request.url()));
  await mkdir(evidenceDir, { recursive: true });

  for (const viewport of viewports) {
    await page.setViewportSize(viewport);
    const cases = viewport.width === 390 || viewport.width === 768 || viewport.width === 1440
      ? routes
      : [{ path: '/settings', current: 'Settings' }];
    for (const route of cases) {
      if (route.path === '/chat') initialRequests.length = 0;
      await page.goto('/#' + route.path);
      if (route.path === '/chat') {
        await expect(page.locator('.chat-workspace')).toBeVisible();
        await expect(page.locator('.chat-onboarding')).toBeVisible();
        const pageModulesRequested = initialRequests.filter(url => ['ConnectionsPage', 'SettingsPage', 'LibraryPage', 'ScheduledTasksPage', 'AgentsPage', 'GroupBoard', 'OwnerQueue', 'ProjectHome'].some(name => url.includes(name)));
        expect(pageModulesRequested, JSON.stringify(pageModulesRequested)).toEqual([]);
      } else {
        await waitForRoute(page);
      }

      if (route.current) {
        const currentRows = page.locator('.sidebar-nav .nav-row[aria-current="page"]');
        await expect(currentRows).toHaveCount(1);
        await expect(currentRows.first()).toContainText(route.current);
      } else {
        await expect(page.locator('.sidebar-nav .nav-row[aria-current="page"]')).toHaveCount(0);
      }

      if (route.path === '/library') {
        await expect(page.locator('.library-scroll')).toBeVisible();
        const layout = await page.evaluate(() => {
          const topbar = document.querySelector<HTMLElement>('.topbar');
          const scroll = document.querySelector<HTMLElement>('.library-scroll');
          const header = document.querySelector<HTMLElement>('.library-header');
          if (!scroll || !header) return null;
          return {
            headerTop: header.getBoundingClientRect().top,
            topbarBottom: topbar?.getBoundingClientRect().bottom ?? 48,
            leftPadding: Number.parseFloat(getComputedStyle(scroll).paddingLeft),
            headerLeft: header.getBoundingClientRect().left,
            scrollLeft: scroll.getBoundingClientRect().left
          };
        });
        expect(layout).not.toBeNull();
        expect(layout!.headerTop).toBeGreaterThanOrEqual(layout!.topbarBottom);
        expect(layout!.leftPadding).toBeGreaterThanOrEqual(viewport.width <= 768 ? 16 : 24);
        expect(layout!.headerLeft).toBeGreaterThanOrEqual(layout!.scrollLeft + layout!.leftPadding - 1);
        await expect(page.locator('.library-header-actions button')).toHaveCount(2);
        await expectNoHorizontalOverflow(page);
        if (viewport.width !== 390 || browserName !== 'chromium') {
          await takeEvidenceScreenshot(page, { path: resolve(evidenceDir, browserName + '-library-' + viewport.width + '.png'), caret: 'initial' });
        }
      }

      if (route.path === '/settings') {
        // Space M016: settings are tabs, so choose the panel that owns the
        // advanced Coding disclosure before expanding the disclosures.
        await page.getByRole('tab', { name: 'Coding' }).click();
        await expect(page.locator('details.coding-advanced')).toBeVisible();
        await page.locator('details').evaluateAll(nodes => nodes.forEach(node => { (node as HTMLDetailsElement).open = true; }));
        const details = await page.locator('details[open]').count();
        expect(details).toBeGreaterThan(0);
        await expectNoHorizontalOverflow(page);
        const advancedFields = await page.evaluate(() => {
          const page = document.querySelector<HTMLElement>('.page-scroll');
          if (!page) return [];
          const rightEdge = page.getBoundingClientRect().right - Number.parseFloat(getComputedStyle(page).paddingRight);
          return Array.from(page.querySelectorAll<HTMLElement>('.coding-advanced-body input, .coding-advanced-body select, .coding-advanced-body textarea'))
            .filter(element => getComputedStyle(element).display !== 'none' && element.getBoundingClientRect().right > rightEdge + 1)
            .map(element => ({ name: element.getAttribute('aria-label') ?? element.getAttribute('placeholder') ?? element.tagName, right: element.getBoundingClientRect().right, edge: rightEdge }));
        });
        expect(advancedFields, JSON.stringify(advancedFields)).toEqual([]);
        if (viewport.width !== 390 || browserName !== 'chromium') {
          await takeEvidenceScreenshot(page, { path: resolve(evidenceDir, browserName + '-settings-advanced-' + viewport.width + '.png'), caret: 'initial' });
        }
      }

      if (viewport.width === 390 || viewport.width === 1440) await expectVisibleTextAtLeast12px(page);
      await expectAxe(page);
      if (route.path !== '/chat') await expectNoHorizontalOverflow(page);
    }
  }
  await page.setViewportSize({ width: 320, height: 844 });
  await page.goto('/#/settings');
  await waitForRoute(page);
  await page.locator('details').evaluateAll(nodes => nodes.forEach(node => { (node as HTMLDetailsElement).open = true; }));
  await expectNoHorizontalOverflow(page);
  await expectVisibleTextAtLeast12px(page);
  await expectAxe(page);
  expect(runtimeErrors, JSON.stringify(runtimeErrors)).toEqual([]);
});

test('offline retry preserves drafts, section navigation preserves the route, and route changes focus main', async ({ page }) => {
  test.setTimeout(60_000);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/#/chat');
  const composer = page.locator('#message-draft');
  await expect(composer).toBeVisible();
  await composer.fill('keep this draft across an offline transition');
  await page.context().setOffline(true);
  await expect(page.locator('.app-banner')).toContainText('Browser offline');
  await expect(composer).toHaveValue('keep this draft across an offline transition');
  await page.context().setOffline(false);
  await expect(page.locator('.app-banner')).toHaveCount(0, { timeout: 15_000 });
  await expect(composer).toHaveValue('keep this draft across an offline transition');

  await page.getByRole('button', { name: 'Open navigation' }).click();
  const navigation = page.getByRole('dialog', { name: 'Workspace navigation' });
  await navigation.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(page).toHaveURL(/#\/settings$/);
  await expect(page.locator('#main-content')).toBeFocused();
  const settingsHash = new URL(page.url()).hash;
  await page.getByRole('navigation', { name: 'Jump to a settings section' }).getByRole('button', { name: 'About' }).click();
  await expect(page.getByRole('heading', { name: 'About', exact: true })).toBeFocused();
  expect(new URL(page.url()).hash).toBe(settingsHash);
  await page.goto('/#/settings/tools');
  await expect(page.getByRole('heading', { name: 'Tool catalog' })).toBeVisible();
  await expect(page.getByRole('link', { name: 'All settings' })).toHaveAttribute('href', '#/settings');

  const retryPage = await page.context().newPage();
  let healthCalls = 0;
  await retryPage.route('**/api/v1/healthz', async route => {
    healthCalls += 1;
    if (healthCalls === 1) return route.abort();
    if (healthCalls === 2) await new Promise(resolveDelay => setTimeout(resolveDelay, 300));
    return route.continue();
  });
  await retryPage.goto('/#/chat');
  await expect(retryPage.getByRole('alert')).toContainText('Local server unavailable');
  const retryComposer = retryPage.locator('#message-draft');
  const retryButton = retryPage.locator('.app-banner button');
  await expect(retryComposer).toBeDisabled();
  await retryButton.click();
  await expect(retryButton).toBeDisabled();
  await expect(retryPage.locator('.app-banner')).toHaveCount(0, { timeout: 15_000 });
  expect(healthCalls).toBe(2);
  await expect(retryComposer).toBeEnabled();
  await retryComposer.fill('draft after boot retry');
  await expect(retryComposer).toHaveValue('draft after boot retry');
  await retryPage.close();
});

test('fresh isolated configuration guides connection, model selection, and ready chat without hiding conversations', async ({ page, browserName }) => {
  test.skip(browserName !== 'chromium', 'The isolated server lifecycle is exercised once in Chromium.');
  test.setTimeout(150_000);
  const tempRoot = await mkdtemp(resolve(tmpdir(), 'eggui-m010-fresh-'));
  const configDir = resolve(tempRoot, 'config');
  const dataDir = resolve(tempRoot, 'data');
  const port = await freePort();
  let widgetPort = await freePort();
  while (widgetPort === port) widgetPort = await freePort();
  const origin = 'http://127.0.0.1:' + port;
  const mockRoot = mockProviderUrl.slice(0, mockProviderUrl.lastIndexOf('/v1'));
  // The fresh server carries its own control plane, so it gets its own
  // request context: the shared fixture's session belongs to the main
  // origin and cannot authenticate against this one.
  const freshRequest = await playwrightRequest.newContext({
    baseURL: origin,
    extraHTTPHeaders: { Origin: origin, 'Content-Type': 'application/json' }
  });
  const child = spawn('cargo', [
    'run', '-p', 'eggui-server', '--features', 'test-fixtures', '--', 'serve', '--bind', '127.0.0.1:' + port
  ], {
    cwd: resolve(process.cwd(), '..'),
    env: {
      ...process.env,
      EGGUI_CONFIG_DIR: configDir,
      EGGUI_DATA_DIR: dataDir,
      EGGUI_EGGSEARCH_URL: mockRoot + '/mcp',
      EGGUI_WIDGET_PORT: String(widgetPort),
      EGGUI_BOOTSTRAP_ADMIN_PASSWORD: ADMIN_PASSWORD,
      EGGUI_TEST_DEEP_DEADLINE_SECONDS: '30',
      EGGUI_TEST_CHECK_RUNNER: 'fixture'
    },
    stdio: 'ignore'
  });
  let launchError = '';
  child.once('error', error => { launchError = error.message; });
  try {
    await waitForFreshServer(origin + '/api/v1/healthz');
    if (launchError) throw new Error(launchError);
    // H001: sign this browser context in to the fresh control plane before
    // it opens the workspace. The cookie jar is per test, so replacing the
    // host-scoped session cookie does not leak to another spec.
    const login = await freshRequest.post('/api/v1/auth/login', {
      data: { username: ADMIN_USERNAME, password: ADMIN_PASSWORD }
    });
    expect(login.ok(), 'the fresh administrator signs in').toBe(true);
    const freshCookie = sessionCookie(login);
    expect(freshCookie, 'the fresh login sets a session cookie').not.toBeNull();
    await page.context().addCookies([{
      name: SESSION_COOKIE,
      value: freshCookie!,
      domain: new URL(origin).hostname,
      path: '/',
      expires: -1,
      httpOnly: true,
      secure: false,
      sameSite: 'Lax'
    }]);
    await page.goto(origin + '/#/chat');
    await expect(page.getByRole('heading', { name: 'Welcome to EggUI' })).toBeVisible();
    await expect(page.getByRole('link', { name: 'Connect a provider' })).toHaveAttribute('href', '#/connections');
    await page.getByRole('link', { name: 'Connect a provider' }).click();
    await expect(page).toHaveURL(/#\/connections$/);
    await expect(page.getByText('No connections yet')).toBeVisible();

    const created = await freshRequest.post('/api/v1/connections', {
      data: { name: 'M010 fixture provider', base_url: mockProviderUrl }
    });
    expect(created.status()).toBe(201);
    const connection = await created.json() as { id: string };
    await page.reload();
    await page.goto(origin + '/#/chat');
    await expect(page.getByRole('heading', { name: 'Choose a model to begin' })).toBeVisible();
    await expect(page.getByRole('link', { name: 'Choose a model' })).toHaveAttribute('href', '#/connections');

    await page.evaluate((model) => localStorage.setItem('eggui.defaultModel', model), connection.id + ':fixture-model');
    await page.reload();
    await page.goto(origin + '/#/chat');
    await expect(page.getByRole('heading', { name: 'Start a conversation' })).toBeVisible();
    const composer = page.locator('#message-draft');
    await expect(composer).toBeVisible();
    await composer.fill('ready-state composer stays available');

    const conversationResponse = await freshRequest.post('/api/v1/conversations', { data: {} });
    expect(conversationResponse.status()).toBe(201);
    const conversation = await conversationResponse.json() as { id: string };
    await page.goto(origin + '/#/chat/' + conversation.id);
    await expect(page.locator('.chat-onboarding')).toHaveCount(0);
    await expect(page.locator('#message-draft')).toBeVisible();
    await mkdir(evidenceDir, { recursive: true });
    await takeEvidenceScreenshot(page, { path: resolve(evidenceDir, 'chromium-fresh-onboarding-ready.png'), caret: 'initial' });
  } finally {
    await freshRequest.dispose();
    if (child.pid && child.exitCode === null && child.signalCode === null) {
      await new Promise<void>(resolveExit => {
        child.once('exit', () => resolveExit());
        child.kill('SIGTERM');
      });
    }
    await rm(tempRoot, { recursive: true, force: true });
  }
});
