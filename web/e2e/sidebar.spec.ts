import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type APIRequestContext, type Locator, type Page } from '@playwright/test';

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

async function openNavigation(page: Page) {
  // The route effect in App.svelte calls onRouteChange once the app stops
  // booting, and that call closes the drawer. Open it only after boot and the
  // frame that follows, so the drawer is not closed by that single pass.
  await expect(page.locator('.app-shell')).toHaveAttribute('aria-busy', 'false');
  await page.evaluate(() => new Promise<void>((resolve) => {
    requestAnimationFrame(() => requestAnimationFrame(() => resolve()));
  }));
  await page.getByRole('button', { name: 'Open navigation' }).click();
  const drawer = page.locator('.drawer-content');
  await expect(drawer).toBeVisible();
  return drawer;
}

async function expectNewChatInside(sidebar: Locator) {
  const body = sidebar.locator('.sidebar-body');
  const bodyBox = await body.boundingBox();
  const buttonBox = await sidebar.locator('.sidebar-primary-band').getByRole('button', { name: 'New chat', exact: true }).boundingBox();
  expect(buttonBox!.y).toBeGreaterThanOrEqual(bodyBox!.y);
  expect(buttonBox!.y + buttonBox!.height).toBeLessThanOrEqual(bodyBox!.y + bodyBox!.height + 1);
}

async function expectBandOpaque(sidebar: Locator) {
  const covered = await sidebar.locator('.sidebar-primary-band').evaluate(element => {
    const rect = element.getBoundingClientRect();
    const hit = document.elementFromPoint(rect.left + 2, rect.top + rect.height / 2);
    return Boolean(hit?.closest('.sidebar-primary-band'));
  });
  expect(covered).toBe(true);
}

async function expectMenuEscaped(menu: Locator, trigger: Locator, footer: Locator) {
  const [menuBox, triggerBox, footerBox] = await Promise.all([menu.boundingBox(), trigger.boundingBox(), footer.boundingBox()]);
  const menuBottom = menuBox!.y + menuBox!.height;
  expect(menuBottom > footerBox!.y || menuBottom <= triggerBox!.y + 2).toBe(true);

  const visibility = await menu.evaluate(element => ({
    contentHeight: element.scrollHeight,
    renderedHeight: element.clientHeight,
    insideSidebarScrollport: element.closest('.sidebar-body') !== null
  }));
  expect(visibility.contentHeight).toBeLessThanOrEqual(visibility.renderedHeight + 1);
  expect(visibility.insideSidebarScrollport).toBe(false);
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

  // Pages (the Space line replaced the old Library destination), Scheduled,
  // Notifications and Show archive sit between search and the sections.
  const nav = page.locator('.sidebar-nav');
  const search = page.locator('.sidebar-search');
  await expect(nav.getByRole('button', { name: 'Pages', exact: true })).toBeVisible();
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

test('the primary band stays visible and the last row menu escapes the scrollport', async ({ page, request }) => {
  await clearConversations(request);
  await seedConversations(request, 16);

  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto('/');
  await waitForSidebar(page);
  const desktop = page.locator('.app-sidebar');
  await desktop.getByRole('button', { name: 'Show more' }).click();
  const desktopBody = desktop.locator('.sidebar-body');
  await expectNewChatInside(desktop);
  await expectBandOpaque(desktop);
  await desktopBody.evaluate(element => { element.scrollTop = element.scrollHeight; });
  await expect.poll(() => desktopBody.evaluate(element => element.scrollTop)).toBeGreaterThan(0);
  await expectNewChatInside(desktop);
  await expectBandOpaque(desktop);

  const desktopLastRow = desktop.locator('#sidebar-recents-list .conversation-row').last();
  const desktopTrigger = desktopLastRow.getByRole('button', { name: /^Actions for / });
  await desktopTrigger.click();
  const menu = page.locator('.conversation-menu-content');
  await expect(menu).toBeVisible();
  expect(await menu.evaluate(element => element.closest('.conversation-row'))).toBeNull();
  const desktopMenuBox = await menu.boundingBox();
  expect(desktopMenuBox!.x).toBeGreaterThanOrEqual(0);
  expect(desktopMenuBox!.y).toBeGreaterThanOrEqual(0);
  expect(desktopMenuBox!.x + desktopMenuBox!.width).toBeLessThanOrEqual(1280);
  expect(desktopMenuBox!.y + desktopMenuBox!.height).toBeLessThanOrEqual(800);
  await expectMenuEscaped(menu, desktopTrigger, desktop.locator('.sidebar-footer'));
  await page.keyboard.press('Escape');
  await expect(menu).toHaveCount(0);
  await desktopLastRow.getByRole('button', { name: /^Actions for / }).click();
  await expect(menu).toBeVisible();
  await page.mouse.click(1000, 100);
  await expect(menu).toHaveCount(0);

  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  await expect(page.locator('.app-sidebar #sidebar-recents-list .conversation-row')).toHaveCount(8);
  await expect(page.locator('.app-sidebar')).toBeHidden();
  const drawer = await openNavigation(page);
  await drawer.evaluate(async (element) => {
    await Promise.all(element.getAnimations({ subtree: true }).map(animation => animation.finished));
  });
  await expect(drawer.locator('#drawer-recents-list .conversation-row')).toHaveCount(8);
  await drawer.getByRole('button', { name: 'Show more' }).click();
  const drawerBody = drawer.locator('.sidebar-body');
  await expectNewChatInside(drawer);
  await drawerBody.evaluate(element => { element.scrollTop = element.scrollHeight; });
  await expect.poll(() => drawerBody.evaluate(element => element.scrollTop)).toBeGreaterThan(0);
  await expectNewChatInside(drawer);
  await expectBandOpaque(drawer);
  const drawerLastRow = drawer.locator('#drawer-recents-list .conversation-row').last();
  const drawerTrigger = drawerLastRow.getByRole('button', { name: /^Actions for / });
  await drawerTrigger.click();
  await expect(menu).toBeVisible();
  const drawerMenuBox = await menu.boundingBox();
  expect(drawerMenuBox!.x).toBeGreaterThanOrEqual(0);
  expect(drawerMenuBox!.y).toBeGreaterThanOrEqual(0);
  expect(drawerMenuBox!.x + drawerMenuBox!.width).toBeLessThanOrEqual(390);
  expect(drawerMenuBox!.y + drawerMenuBox!.height).toBeLessThanOrEqual(844);
  await expectMenuEscaped(menu, drawerTrigger, drawer.locator('.sidebar-footer'));
  await page.keyboard.press('Escape');
  await expect(menu).toHaveCount(0);
});

test('the row menu creates a project, moves the chat, and closes', async ({ page, request }) => {
  await clearConversations(request);
  const [seeded] = await seedConversations(request, 1);
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto('/');
  await waitForSidebar(page);

  const trigger = page.getByRole('button', { name: `Actions for ${seeded.title}` });
  await trigger.focus();
  await page.keyboard.press('ArrowDown');
  const input = page.getByRole('textbox', { name: 'New project name' });
  await expect(input).toBeFocused();
  await input.fill('Menu-created project');
  await input.press('Enter');
  await expect(page.locator('.conversation-menu-content')).toHaveCount(0);

  const folders = await (await request.get('/api/v1/folders')).json() as Array<{ id: string; name: string }> ;
  const project = folders.find(folder => folder.name === 'Menu-created project');
  expect(project).toBeTruthy();
  // The menu closes as soon as the project is asked for, so the move can land
  // a moment later than the menu's removal.
  await expect.poll(async () => {
    const moved = await (await request.get(`/api/v1/conversations/${seeded.id}`)).json() as { conversation: { folder_id: string | null } };
    return moved.conversation.folder_id;
  }, { timeout: 10_000 }).toBe(project!.id);
});

test('chrome and scheduled surfaces pass axe checks', async ({ page, request }) => {
  await clearConversations(request);
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto('/');
  await waitForSidebar(page);
  for (const selector of ['.chat-panel', '.app-sidebar']) {
    const result = await new AxeBuilder({ page }).include(selector).analyze();
    expect(result.violations.map(violation => violation.id), selector).toEqual([]);
  }

  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  const drawer = await openNavigation(page);
  await expect(page.getByRole('dialog', { name: 'Workspace navigation' })).toBeVisible();
  await drawer.evaluate(async (element) => {
    await Promise.all(element.getAnimations({ subtree: true }).map(animation => animation.finished));
  });
  const drawerAxe = await new AxeBuilder({ page }).include('.drawer-content').analyze();
  expect(drawerAxe.violations.map(violation => violation.id), 'open drawer').toEqual([]);

  await page.goto('/#/scheduled');
  await expect(page.locator('.scheduled-page')).toBeVisible();
  const scheduled = await new AxeBuilder({ page }).include('.scheduled-page').analyze();
  expect(scheduled.violations.map(violation => violation.id), 'scheduled page').toEqual([]);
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
