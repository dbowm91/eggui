import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { gotoSettings } from './settings-nav';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const headers = { Origin: origin, 'Content-Type': 'application/json' };

// The manager supports the multi-step owner path: create, start, stop and delete.
test.describe.configure({ timeout: 150_000 });

async function clearWorkspaces(request: APIRequestContext) {
  // The suite runs before the workspace routes exist on some branches; a missing
  // route must not hide the UI assertions, so only a successful list is used.
  const response = await request.get('/api/v1/coding/workspaces?include_deleted=true');
  if (!response.ok()) return;
  const body = await response.json() as { workspaces?: { id: string }[] };
  for (const workspace of body.workspaces ?? []) {
    await request.delete(`/api/v1/coding/workspaces/${workspace.id}`, { headers: { Origin: origin } });
  }
}

async function openManagerFromMenu(page: Page) {
  await page.locator('.profile-trigger').click();
  const item = page.getByRole('menuitem', { name: /Workspaces/ });
  await expect(item).toBeVisible();
  await item.click();
  await expect(page.locator('.workspace-manager')).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Coding workspaces', exact: true })).toBeVisible();
}

async function waitForShell(page: Page) {
  await expect(page.getByRole('region', { name: 'Chat workspace' })).toBeVisible({ timeout: 30_000 });
}

test('the profile menu opens the manager, traps focus and returns focus to the trigger', async ({ page, request }) => {
  await clearWorkspaces(request);
  await page.goto('/');
  await waitForShell(page);
  await openManagerFromMenu(page);

  // There is no path field anywhere: the server allocates the workspace.
  await expect(page.getByLabel(/path/i)).toHaveCount(0);

  // Focus starts inside the dialog and Tab never leaves it.
  await expect.poll(() => page.evaluate(() => Boolean(document.activeElement?.closest('.workspace-manager'))))
    .toBe(true);
  for (let step = 0; step < 6; step += 1) {
    await page.keyboard.press('Tab');
    expect(await page.evaluate(() => Boolean(document.activeElement?.closest('.workspace-manager')))).toBe(true);
  }

  await page.keyboard.press('Escape');
  await expect(page.locator('.workspace-manager')).toHaveCount(0);
  await expect(page.locator('.profile-trigger')).toBeFocused();
});

test('the manager opens and closes entirely from the keyboard', async ({ page, request }) => {
  await clearWorkspaces(request);
  await page.goto('/');
  await waitForShell(page);

  await page.locator('.profile-trigger').focus();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('menuitem', { name: /Connections/ })).toBeVisible();
  const workspacesItem = page.getByRole('menuitem', { name: /Workspaces/ });
  for (let step = 0; step < 4; step += 1) {
    const focused = await workspacesItem.evaluate(element => element === document.activeElement);
    if (focused) break;
    await page.keyboard.press('ArrowDown');
  }
  await expect(workspacesItem).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page.locator('.workspace-manager')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.locator('.workspace-manager')).toHaveCount(0);
  await expect(page.locator('.profile-trigger')).toBeFocused();
});

test('creates, starts, stops and deletes a workspace from the manager', async ({ page, request }) => {
  await clearWorkspaces(request);
  await page.goto('/');
  await waitForShell(page);
  await openManagerFromMenu(page);

  await expect(page.getByText('No coding workspaces yet')).toBeVisible();
  const title = `E2E workspace ${Date.now()}`;
  await page.getByLabel('New workspace title (optional)').fill(title);
  await page.getByRole('button', { name: 'Create workspace' }).click();

  const row = page.locator('.workspace-row').filter({ hasText: title });
  await expect(row).toBeVisible({ timeout: 30_000 });
  await expect(row.getByText('Stopped', { exact: true })).toBeVisible();

  await row.getByRole('button', { name: 'Start', exact: true }).click();
  const running = row.getByText('Running', { exact: true });
  const alerts = page.locator('.workspace-body [role="alert"]');
  await expect(async () => {
    const isRunning = (await running.count()) > 0;
    const alertText = (await alerts.allInnerTexts()).join(' ');
    const rowText = await row.innerText();
    expect(isRunning || /runtime/i.test(alertText) || /runtime/i.test(rowText)).toBe(true);
  }).toPass({ timeout: 90_000 });

  if ((await running.count()) > 0) {
    await row.getByRole('button', { name: 'Stop', exact: true }).click();
    await expect(row.getByText('Stopped', { exact: true })).toBeVisible({ timeout: 90_000 });
  } else {
    // No VM on this host: the UI must say the runtime is not ready and keep the
    // workspace stopped or in error. It must never pretend a VM is running.
    const text = `${(await alerts.allInnerTexts()).join(' ')} ${await row.innerText()}`;
    expect(text).toMatch(/runtime/i);
    await expect(row.getByText(/Stopped|Error/).first()).toBeVisible();
  }

  await row.getByRole('button', { name: 'Delete', exact: true }).click();
  const confirm = page.getByRole('group', { name: /Confirm delete/ });
  await expect(confirm).toContainText(title);
  await confirm.getByRole('button', { name: 'Delete workspace' }).click();
  await expect(page.locator('.workspace-row').filter({ hasText: title })).toHaveCount(0, { timeout: 30_000 });
  await expect(page.getByText('No coding workspaces yet')).toBeVisible();
});

test('saves the workspace TTL and rejects an out-of-range value inline', async ({ page, request }) => {
  await gotoSettings(page, 'coding');
  const section = page.locator('section[aria-labelledby="coding-title"]');
  await expect(section).toBeVisible({ timeout: 30_000 });
  await expect(section).toContainText('Coding runs in a local Linux VM.');

  const ttl = section.getByLabel('Workspace lifetime (days)');
  await ttl.fill('4000');
  await expect(section.getByText(/from 0 to 3650/)).toBeVisible();
  await ttl.fill('30');
  await expect(section.getByText(/from 0 to 3650/)).toHaveCount(0);

  await section.getByRole('button', { name: 'Save workspace limits' }).click();
  await expect(page.getByText('Workspace limits saved.')).toBeVisible({ timeout: 15_000 });
  await expect.poll(async () => (await (await request.get('/api/v1/settings')).json() as {
    coding_workspace_ttl_days?: number;
  }).coding_workspace_ttl_days).toBe(30);

  // Leave the fixture server at the default so later specs are not pruned.
  await ttl.fill('0');
  await section.getByRole('button', { name: 'Save workspace limits' }).click();
  await expect.poll(async () => (await (await request.get('/api/v1/settings')).json() as {
    coding_workspace_ttl_days?: number;
  }).coding_workspace_ttl_days).toBe(0);
});
