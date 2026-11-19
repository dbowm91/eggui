import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/chat/006/screenshots');

type Seeded = { id: string; title: string };

async function clearConversations(request: APIRequestContext) {
  const prior = await (await request.get('/api/v1/conversations?include_archived=true&limit=100&offset=0')).json() as Array<{ id: string }>;
  for (const item of prior) {
    await request.delete(`/api/v1/conversations/${item.id}`, { headers: { Origin: origin } });
  }
}

async function seedConversations(request: APIRequestContext, count: number): Promise<Seeded[]> {
  const seeded: Seeded[] = [];
  for (let index = 0; index < count; index += 1) {
    const created = await request.post('/api/v1/conversations', { headers, data: '{}' });
    expect(created.status()).toBe(201);
    const summary = await created.json() as { id: string };
    const title = `Fixture chat ${String(index + 1).padStart(2, '0')}`;
    const patched = await request.patch(`/api/v1/conversations/${summary.id}`, { headers, data: { title } });
    expect(patched.ok()).toBe(true);
    seeded.push({ id: summary.id, title });
  }
  return seeded;
}

async function sidebarWidth(page: Page) {
  return (await page.locator('.app-sidebar').boundingBox())!.width;
}

async function waitForSidebar(page: Page) {
  await expect(page.getByRole('region', { name: 'Chat workspace' })).toBeVisible();
  await expect(page.locator('.app-sidebar')).toBeVisible();
}

async function dragHandle(page: Page, deltaX: number) {
  const handle = page.getByRole('separator', { name: 'Resize sidebar' });
  const box = (await handle.boundingBox())!;
  const x = box.x + box.width / 2;
  const y = box.y + Math.min(160, box.height / 2);
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + deltaX, y, { steps: 10 });
  await page.mouse.up();
}

test('sidebar width drags, clamps, persists, and resets', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  await clearConversations(request);
  const consoleErrors: string[] = [];
  page.on('pageerror', error => consoleErrors.push(`pageerror: ${error.message}`));
  page.on('console', message => { if (message.type() === 'error') consoleErrors.push(`console: ${message.text()}`); });

  await page.setViewportSize({ width: 1280, height: 900 });
  await page.goto('/');
  await waitForSidebar(page);
  await expect.poll(() => sidebarWidth(page)).toBe(274);
  await page.screenshot({ path: resolve(evidence, 'sidebar-default.png'), fullPage: true });

  await dragHandle(page, 86);
  await expect.poll(() => sidebarWidth(page)).toBe(360);
  await expect(page.getByRole('separator', { name: 'Resize sidebar' })).toHaveAttribute('aria-valuenow', '360');
  await expect(page.getByRole('separator', { name: 'Resize sidebar' })).toHaveAttribute('aria-valuetext', '360 pixels');
  expect(await page.evaluate(() => localStorage.getItem('eggui.sidebarWidth'))).toBe('360');
  await page.screenshot({ path: resolve(evidence, 'sidebar-widened.png'), fullPage: true });

  await page.reload();
  await waitForSidebar(page);
  await expect.poll(() => sidebarWidth(page)).toBe(360);

  await page.evaluate(() => localStorage.setItem('eggui.sidebarWidth', '9999'));
  await page.reload();
  await waitForSidebar(page);
  await expect.poll(() => sidebarWidth(page)).toBe(420);

  await page.evaluate(() => localStorage.setItem('eggui.sidebarWidth', '10'));
  await page.reload();
  await waitForSidebar(page);
  await expect.poll(() => sidebarWidth(page)).toBe(240);

  const handle = page.getByRole('separator', { name: 'Resize sidebar' });
  await handle.focus();
  await page.keyboard.press('Home');
  await expect.poll(() => sidebarWidth(page)).toBe(240);
  await page.keyboard.press('End');
  await expect.poll(() => sidebarWidth(page)).toBe(420);
  await page.keyboard.press('ArrowLeft');
  await expect.poll(() => sidebarWidth(page)).toBe(412);
  await page.keyboard.press('Shift+ArrowLeft');
  await expect.poll(() => sidebarWidth(page)).toBe(380);
  await handle.dblclick();
  await expect.poll(() => sidebarWidth(page)).toBe(274);
  expect(await page.evaluate(() => localStorage.getItem('eggui.sidebarWidth'))).toBe('274');

  // The resize path writes a CSS custom property through CSSOM; the sidebar
  // element itself must not carry an inline style attribute.
  expect(await page.locator('.app-sidebar').evaluate(element => element.getAttribute('style'))).toBeNull();
  expect(await page.evaluate(() => document.documentElement.style.getPropertyValue('--sidebar-width'))).toBe('274px');

  await page.setViewportSize({ width: 1024, height: 900 });
  await expect(page.locator('.app-sidebar')).toBeHidden();
  await expect(page.getByRole('separator', { name: 'Resize sidebar' })).toBeHidden();

  for (const width of [320, 390, 768]) {
    await page.setViewportSize({ width, height: 900 });
    expect(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth), `overflow at ${width}px`).toBe(false);
  }
  expect(consoleErrors).toEqual([]);
});

test('sections collapse independently and remember their state', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  await clearConversations(request);
  const existingFolders = await (await request.get('/api/v1/folders')).json() as Array<{ id: string }>;
  for (const folder of existingFolders) {
    await request.delete(`/api/v1/folders/${folder.id}`, { headers: { Origin: origin } });
  }
  const projectResponse = await request.post('/api/v1/folders', { headers, data: { name: 'Sidebar section fixture' } });
  expect(projectResponse.status()).toBe(201);
  const seeded = await seedConversations(request, 1);

  await page.setViewportSize({ width: 1280, height: 900 });
  await page.goto('/');
  await waitForSidebar(page);

  const projectsToggle = page.getByRole('button', { name: 'Projects', exact: true });
  const recentsToggle = page.getByRole('button', { name: 'Recents', exact: true });
  await expect(page.locator('#sidebar-pinned-content')).toHaveCount(0);
  await expect(projectsToggle).toHaveAttribute('aria-expanded', 'true');

  await projectsToggle.click();
  await expect(projectsToggle).toHaveAttribute('aria-expanded', 'false');
  await expect(page.locator('#sidebar-projects-content')).toBeHidden();
  await expect(page.locator('#sidebar-projects-content')).toHaveCount(1);
  await recentsToggle.click();
  await expect(page.locator('#sidebar-recents-content')).toBeHidden();
  await page.screenshot({ path: resolve(evidence, 'sidebar-collapsed.png'), fullPage: true });

  await page.reload();
  await waitForSidebar(page);
  await expect(page.getByRole('button', { name: 'Projects', exact: true })).toHaveAttribute('aria-expanded', 'false');
  await expect(page.getByRole('button', { name: 'Recents', exact: true })).toHaveAttribute('aria-expanded', 'false');
  expect(await page.evaluate(() => localStorage.getItem('eggui.sidebarSections'))).toBe(JSON.stringify({ pinned: true, projects: false, recents: false }));

  // Reopen Projects from the keyboard and use the create form that lands there.
  await page.getByRole('button', { name: 'Projects', exact: true }).focus();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('button', { name: 'Projects', exact: true })).toHaveAttribute('aria-expanded', 'true');
  await page.getByRole('button', { name: 'Create project' }).click();
  await expect(page.getByLabel('Project name')).toBeFocused();

  // Pinned appears with the first pinned chat, and its collapsed state survives.
  await page.getByRole('button', { name: 'Recents', exact: true }).click();
  await expect(page.locator('#sidebar-recents-content')).toBeVisible();
  await page.getByRole('button', { name: 'Pin chat' }).click();
  const pinned = page.locator('section[aria-label="Pinned conversations"]');
  await expect(pinned).toBeVisible();
  await expect(pinned.getByRole('button', { name: 'Unpin chat' })).toHaveAttribute('aria-pressed', 'true');
  await page.getByRole('button', { name: 'Pinned', exact: true }).click();
  await expect(page.locator('#sidebar-pinned-content')).toBeHidden();
  await page.reload();
  await waitForSidebar(page);
  await expect(page.locator('section[aria-label="Pinned conversations"]')).toBeVisible();
  await expect(page.locator('#sidebar-pinned-content')).toBeHidden();

  // Unpinning removes the section but keeps the remembered state for the return.
  await request.put(`/api/v1/conversations/${seeded[0].id}/organization`, { headers, data: { pinned: false } });
  await page.reload();
  await waitForSidebar(page);
  await expect(page.locator('section[aria-label="Pinned conversations"]')).toHaveCount(0);
  await page.getByRole('button', { name: 'Pin chat' }).click();
  await expect(page.locator('section[aria-label="Pinned conversations"]')).toBeVisible();
  await expect(page.locator('#sidebar-pinned-content')).toBeHidden();
});

test('recents are undated, capped at eight, and expand on demand', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  await clearConversations(request);
  const seeded = await seedConversations(request, 10);

  await page.setViewportSize({ width: 1280, height: 900 });
  await page.goto('/');
  await waitForSidebar(page);

  const rows = page.locator('#sidebar-recents-list .conversation-row');
  await expect(rows).toHaveCount(8);
  await expect(page.locator('#sidebar-recents-content')).not.toContainText('Today');
  await expect(page.locator('#sidebar-recents-content')).not.toContainText('Yesterday');
  await expect(page.locator('#sidebar-recents-content')).not.toContainText('Previous 7 days');
  await expect(page.locator('#sidebar-recents-content')).not.toContainText('Older');
  await page.screenshot({ path: resolve(evidence, 'recents-collapsed.png'), fullPage: true });

  const showMore = page.getByRole('button', { name: 'Show more' });
  await expect(showMore).toHaveAttribute('aria-expanded', 'false');
  await showMore.click();
  await expect(rows).toHaveCount(10);
  await expect(page.getByRole('button', { name: 'Show less' })).toHaveAttribute('aria-expanded', 'true');

  await page.getByRole('button', { name: 'Show less' }).click();
  await expect(rows).toHaveCount(8);

  // A deep link to a chat outside the collapsed slice reveals its own row.
  const oldest = seeded[0];
  await page.goto(`/#/chat/${oldest.id}`);
  await waitForSidebar(page);
  await expect(rows).toHaveCount(10);
  const selectedRow = page.locator(`#sidebar-recents-list [data-conversation-id="${oldest.id}"]`);
  await expect(selectedRow).toHaveAttribute('aria-current', 'page');
  await expect(selectedRow).toBeVisible();
  await page.screenshot({ path: resolve(evidence, 'recents-deep-link-expanded.png'), fullPage: true });

  // Pinned chats leave Recents entirely.
  await request.put(`/api/v1/conversations/${seeded[1].id}/organization`, { headers, data: { pinned: true } });
  await page.reload();
  await waitForSidebar(page);
  await expect(page.locator(`#sidebar-recents-list [data-conversation-id="${seeded[1].id}"]`)).toHaveCount(0);
  await expect(page.locator(`section[aria-label="Pinned conversations"] [data-conversation-id="${seeded[1].id}"]`)).toBeVisible();
});

test('fresh sidebars hide empty sections and keep destinations under search', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  await clearConversations(request);
  const folders = await (await request.get('/api/v1/folders')).json() as Array<{ id: string }>;
  for (const folder of folders) {
    await request.delete(`/api/v1/folders/${folder.id}`, { headers: { Origin: origin } });
  }

  await page.setViewportSize({ width: 1280, height: 900 });
  await page.goto('/');
  await waitForSidebar(page);

  // A fresh install has no Pinned and no empty Recents section.
  await expect(page.locator('section[aria-label="Pinned conversations"]')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Recents', exact: true })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Projects', exact: true })).toHaveCount(0);
  const emptyProjects = page.locator('section[aria-label="Projects"]');
  await expect(emptyProjects.getByLabel('Project name')).toBeVisible();

  // Library, Scheduled, Notifications and Show archive sit between search and the sections.
  const nav = page.locator('.sidebar-nav');
  const search = page.locator('.sidebar-search');
  await expect(nav.getByRole('button', { name: 'Library', exact: true })).toBeVisible();
  await expect(nav.getByRole('button', { name: 'Scheduled', exact: true })).toBeVisible();
  await expect(nav.getByRole('button', { name: /^Notifications/ })).toBeVisible();
  await expect(nav.getByRole('button', { name: 'Show archive', exact: true })).toBeVisible();
  expect(await page.evaluate(() => {
    const searchEl = document.querySelector('.sidebar-search');
    const navEl = document.querySelector('.sidebar-nav');
    const projects = document.querySelector('section[aria-label="Projects"]');
    if (!searchEl || !navEl || !projects) return false;
    const afterSearch = Boolean(searchEl.compareDocumentPosition(navEl) & Node.DOCUMENT_POSITION_FOLLOWING);
    const beforeSections = Boolean(navEl.compareDocumentPosition(projects) & Node.DOCUMENT_POSITION_FOLLOWING);
    return afterSearch && beforeSections;
  })).toBe(true);

  // The profile row no longer carries a disclosure arrow.
  await expect(page.locator('.profile-trigger svg')).toHaveCount(0);

  // A project-only chat does not resurrect Recents; one unfiled chat does.
  const project = await (await request.post('/api/v1/folders', { headers, data: { name: 'Quiet project' } })).json() as { id: string };
  await request.post('/api/v1/conversations', { headers, data: { folder_id: project.id } });
  await page.reload();
  await waitForSidebar(page);
  await expect(page.locator('section[aria-label="Pinned conversations"]')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Recents', exact: true })).toHaveCount(0);

  await request.post('/api/v1/conversations', { headers, data: {} });
  await page.reload();
  await waitForSidebar(page);
  await expect(page.getByRole('button', { name: 'Recents', exact: true })).toBeVisible();
});

test('row pin toggles without navigating and the menu item still works', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  await clearConversations(request);
  const seeded = await seedConversations(request, 1);

  await page.setViewportSize({ width: 1280, height: 900 });
  await page.goto('/');
  await waitForSidebar(page);
  const before = page.url();
  const beforeHash = await page.evaluate(() => window.location.hash);

  const pin = page.getByRole('button', { name: 'Pin chat' });
  await expect(pin).toHaveAttribute('aria-pressed', 'false');
  await pin.click();
  await expect(page.locator('section[aria-label="Pinned conversations"]')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Unpin chat' })).toHaveAttribute('aria-pressed', 'true');
  expect(page.url()).toBe(before);
  expect(await page.evaluate(() => window.location.hash)).toBe(beforeHash);

  const menu = page.getByRole('button', { name: `Actions for ${seeded[0].title}` });
  await menu.click();
  await page.getByRole('menuitem', { name: 'Unpin', exact: true }).click();
  await expect(page.locator('section[aria-label="Pinned conversations"]')).toHaveCount(0);
  expect(page.url()).toBe(before);
  await page.screenshot({ path: resolve(evidence, 'row-pin.png'), fullPage: true });
});

test.describe('touch layout', () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test('drawer keeps its width and exposes row actions without hover', async ({ page, request }) => {
    await mkdir(evidence, { recursive: true });
    await clearConversations(request);
    await seedConversations(request, 2);

    await page.goto('/');
    await expect(page.locator('.app-sidebar')).toBeHidden();
    await page.getByRole('button', { name: 'Open navigation' }).click();
    const drawer = page.locator('.drawer-content');
    await expect(drawer).toBeVisible();
    // Chromium reports a subpixel fraction for a 340px CSS width.
    expect((await drawer.boundingBox())!.width).toBeLessThanOrEqual(340.5);

    const pin = drawer.getByRole('button', { name: 'Pin chat' }).first();
    await expect(pin).toBeVisible();
    expect(await pin.evaluate(element => getComputedStyle(element).opacity)).toBe('1');
    const menu = drawer.getByRole('button', { name: /^Actions for / }).first();
    expect(await menu.evaluate(element => getComputedStyle(element).opacity)).toBe('1');
    await page.screenshot({ path: resolve(evidence, 'touch-row-actions.png'), fullPage: true });
  });
});
