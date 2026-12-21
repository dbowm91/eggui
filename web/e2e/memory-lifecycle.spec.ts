import { mkdir, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { mockProviderOrigin } from './test-config';
import { gotoSettings } from './settings-nav';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/memory/014/screenshots');

type Memory = { id: string; title: string; status: string; cold: boolean; pinned: boolean; user_edited: boolean };
type MemoryHealthStatus = {
  health: {
    status_counts: { active: number; cold: number; superseded: number; quarantined: number };
    protected_counts: { pinned: number; profile: number; user_edited: number };
  };
};

async function clearMemory(request: APIRequestContext) {
  await request.post('/api/v1/memories/clear', { headers, data: { scope: 'global' } });
  const folders = await (await request.get('/api/v1/folders')).json() as Array<{ id: string }>;
  for (const folder of folders) {
    await request.post('/api/v1/memories/clear', { headers, data: { scope: 'project', folder_id: folder.id } });
  }
}

async function createMemory(
  request: APIRequestContext,
  scope: 'global' | 'project',
  folderId: string | null,
  title: string,
  content: string,
  pinned = false,
  entities: string[] = []
): Promise<Memory> {
  const created = await request.post('/api/v1/memories', {
    headers,
    data: {
      scope,
      folder_id: folderId ?? undefined,
      kind: 'fact',
      title,
      content,
      retrieval_keys: '',
      pinned,
      entities
    }
  });
  expect(created.status()).toBe(201);
  return await created.json() as Memory;
}

async function createFolder(request: APIRequestContext, name: string): Promise<{ id: string }> {
  const created = await request.post('/api/v1/folders', { headers, data: { name } });
  expect(created.status()).toBe(201);
  return await created.json() as { id: string };
}

async function listMemories(request: APIRequestContext, query: string): Promise<Memory[]> {
  const response = await request.get(`/api/v1/memories?${query}`);
  expect(response.status()).toBe(200);
  return await response.json() as Memory[];
}

async function consolidateDuplicates(
  request: APIRequestContext,
  folder: { id: string },
  predecessorTitle: string
): Promise<{ predecessor: Memory; successor: Memory }> {
  const content = `shared consolidation content for ${predecessorTitle}`;
  const entity = `consolidation entity ${predecessorTitle}`;
  const first = await createMemory(request, 'project', folder.id, predecessorTitle, content, false, [entity]);
  const second = await createMemory(request, 'project', folder.id, `${predecessorTitle} successor`, content, false, [entity]);
  const enqueued = await request.post('/api/v1/memories/consolidate', {
    headers,
    data: { scope: 'project', folder_id: folder.id }
  });
  expect(enqueued.status()).toBe(202);
  await expect.poll(
    async () => {
      const superseded = await listMemories(
        request,
        `scope=project&folder_id=${folder.id}&status=superseded`
      );
      return superseded.length === 1 ? superseded[0].id : null;
    },
    { timeout: 45_000, intervals: [500, 1_000, 2_000] }
  ).not.toBeNull();
  const superseded = await listMemories(
    request,
    `scope=project&folder_id=${folder.id}&status=superseded`
  );
  const active = await listMemories(request, `scope=project&folder_id=${folder.id}&status=active`);
  expect(superseded).toHaveLength(1);
  expect(active).toHaveLength(1);
  expect([first.id, second.id]).toContain(superseded[0].id);
  return { predecessor: superseded[0], successor: active[0] };
}

function memoryRow(page: Page, title: string) {
  return page.locator('.memory-item').filter({
    has: page.getByRole('heading', { name: title, exact: true })
  });
}

async function focusByKeyboard(page: Page, locator: ReturnType<Page['getByRole']>) {
  await locator.focus();
  await expect(locator).toBeFocused();
}

test.beforeEach(async ({ request }) => {
  await mkdir(evidence, { recursive: true });
  await request.post(`${mockProviderOrigin}/__test/reset`);
  await request.patch('/api/v1/settings', {
    headers,
    data: {
      memory_enabled: true,
      memory_auto_capture: false,
      memory_sensitive_auto_capture: false,
      web_search_enabled: false
    }
  });
  await clearMemory(request);
});

test('memory health, cold filter, warm, restore and protected conflict are keyboard accessible', async ({ page, request }) => {
  test.setTimeout(180_000);
  const statusBefore = await (await request.get('/api/v1/memories/status')).json() as MemoryHealthStatus;
  const base = statusBefore.health;
  const activeExpected = base.status_counts.active + 3;
  const coldBase = base.status_counts.cold;
  const pinnedExpected = base.protected_counts.pinned + 1;
  await createMemory(request, 'global', null, 'Health warm fixture', 'A warm fixture remains in ordinary context.');
  await createMemory(request, 'global', null, 'Health cold fixture', 'A cold fixture tests the reversible cold tier.');
  await createMemory(request, 'global', null, 'Health pinned fixture', 'A pinned fixture stays protected from cold.', true);

  const protectedFolder = await createFolder(request, `Protected restore project ${Date.now()}`);
  const protectedPair = await consolidateDuplicates(request, protectedFolder, 'Restore protected target');
  const pinned = await request.patch(`/api/v1/memories/${protectedPair.successor.id}`, {
    headers,
    data: { pinned: true }
  });
  expect(pinned.status()).toBe(200);

  const restoreFolder = await createFolder(request, `Restore success project ${Date.now()}`);
  const restorePair = await consolidateDuplicates(request, restoreFolder, 'Restore unprotected target');

  await gotoSettings(page, 'memory');
  await expect(page.getByRole('heading', { name: 'Memory health', exact: true })).toBeVisible();
  const healthCounts = page.locator('.memory-health-counts');
  const activeCount = new RegExp(`^Active ${activeExpected}$`);
  const coldBaseCount = new RegExp(`^Cold ${coldBase}$`);
  await expect(healthCounts.getByRole('listitem').filter({ hasText: activeCount })).toBeVisible({ timeout: 15_000 });
  await expect(healthCounts.getByRole('listitem').filter({ hasText: coldBaseCount })).toBeVisible();
  await expect(healthCounts.getByRole('listitem').filter({ hasText: new RegExp(`^Superseded ${base.status_counts.superseded}$`) })).toBeVisible();
  await expect(healthCounts.getByRole('listitem').filter({ hasText: new RegExp(`^Quarantined ${base.status_counts.quarantined}$`) })).toBeVisible();
  const pinnedCount = page.locator('.memory-health-panel');
  await expect(pinnedCount).toContainText(`Protected: ${pinnedExpected} pinned`);

  // Health refresh is reachable and operable from the keyboard.
  const refresh = page.getByRole('button', { name: 'Refresh health' });
  await focusByKeyboard(page, refresh);
  await page.keyboard.press('Enter');
  await expect(healthCounts.getByRole('listitem').filter({ hasText: activeCount })).toBeVisible({ timeout: 15_000 });

  // Move a warm item to cold, then filter the library to cold rows.
  const toolbar = page.locator('.memory-toolbar');
  const scopeSelect = toolbar.getByRole('combobox', { name: 'Scope', exact: true });
  await focusByKeyboard(page, scopeSelect);
  await scopeSelect.selectOption('all');
  const statusSelect = toolbar.getByRole('combobox', { name: 'Status', exact: true });
  await focusByKeyboard(page, statusSelect);
  await statusSelect.selectOption('active');
  const coldItem = memoryRow(page, 'Health cold fixture');
  await expect(coldItem).toBeVisible();
  await coldItem.getByRole('button', { name: 'Move to cold: Health cold fixture' }).click();
  await expect(coldItem.locator('.badge', { hasText: 'Cold' })).toBeVisible({ timeout: 15_000 });
  await expect(healthCounts.getByRole('listitem').filter({ hasText: new RegExp(`^Cold ${coldBase + 1}$`) })).toBeVisible({ timeout: 15_000 });
  await expect(healthCounts.getByRole('listitem').filter({ hasText: activeCount })).toBeVisible();

  await statusSelect.selectOption('cold');
  await expect(page.locator('.memory-item')).toHaveCount(1);
  await expect(memoryRow(page, 'Health cold fixture')).toBeVisible();
  await expect(memoryRow(page, 'Health warm fixture')).toHaveCount(0);
  await page.locator('.memory-health-panel').scrollIntoViewIfNeeded();
  await page.screenshot({ path: resolve(evidence, 'memory-health-cold-filter.png'), fullPage: true });

  // Warm the cold row back into ordinary memory.
  await page.getByRole('button', { name: 'Warm memory Health cold fixture' }).click();
  await expect(page.locator('.empty-state').getByText('No memories match these filters')).toBeVisible({ timeout: 15_000 });
  await expect(healthCounts.getByRole('listitem').filter({ hasText: coldBaseCount })).toBeVisible({ timeout: 15_000 });
  await page.screenshot({ path: resolve(evidence, 'memory-health-warm-back.png'), fullPage: true });

  // The health panel passes an axe scan and exposes an accessibility tree snapshot.
  const scan = await new AxeBuilder({ page }).include('.memory-health-panel').analyze();
  expect(scan.violations).toEqual([]);
  const aria = await page.locator('.memory-health-panel').ariaSnapshot();
  expect(aria).toContain('Memory health');
  expect(aria).toContain('Refresh health');
  await writeFile(resolve(evidence, 'memory-health-aria.yml'), aria, 'utf8');

  // A restore refused because the active successor is pinned keeps both rows intact.
  await statusSelect.selectOption('superseded');
  const protectedRow = memoryRow(page, protectedPair.predecessor.title);
  await expect(protectedRow).toBeVisible({ timeout: 15_000 });
  await protectedRow.getByRole('button', { name: `Restore memory ${protectedPair.predecessor.title}` }).click();
  await expect(protectedRow.locator('.alert--error')).toContainText('successor_protected', { timeout: 15_000 });
  const protectedAfter = await listMemories(
    request,
    `scope=project&folder_id=${protectedFolder.id}&status=all`
  );
  expect(protectedAfter.find(item => item.id === protectedPair.predecessor.id)?.status).toBe('superseded');
  expect(protectedAfter.find(item => item.id === protectedPair.successor.id)?.status).toBe('active');
  expect(protectedAfter.find(item => item.id === protectedPair.successor.id)?.pinned).toBe(true);
  await protectedRow.scrollIntoViewIfNeeded();
  await page.screenshot({ path: resolve(evidence, 'memory-restore-protected-error.png'), fullPage: true });

  // An unprotected successor is replaced by the restored row in one transaction.
  await statusSelect.selectOption('all');
  await statusSelect.selectOption('superseded');
  const restoreRow = memoryRow(page, restorePair.predecessor.title);
  await expect(restoreRow).toBeVisible({ timeout: 15_000 });
  await restoreRow.getByRole('button', { name: `Restore memory ${restorePair.predecessor.title}` }).click();
  await expect(restoreRow).toHaveCount(0, { timeout: 15_000 });
  const restoredAfter = await listMemories(request, `scope=project&folder_id=${restoreFolder.id}&status=all`);
  const restored = restoredAfter.find(item => item.id === restorePair.predecessor.id);
  expect(restored?.status).toBe('active');
  expect(restored?.user_edited).toBe(true);
  expect(restoredAfter.find(item => item.id === restorePair.successor.id)?.status).toBe('superseded');
  await page.screenshot({ path: resolve(evidence, 'memory-restore-success.png'), fullPage: true });
});
