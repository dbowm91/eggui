import { execFileSync } from 'node:child_process';
import { mkdir, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { gotoSettings } from './settings-nav';

// The browser gate covers the owner's memory proposal queue. Pending
// proposals are seeded into the local e2e store (like a dream would leave
// them), then the owner applies a valid batch, sees a stale batch roll back,
// rejects a batch and reads expiry state. No provider call is made.

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/agents/003/screenshots');
const dataDir = resolve(process.cwd(), process.env.EGGUI_E2E_DATA_DIR ?? '../target/e2e-data');
const controlDatabase = resolve(dataDir, 'control.sqlite3');
const sqlite = process.env.EGGUI_SQLITE_BIN ?? 'sqlite3';

function adminDatabase(): string {
  const root = execFileSync(sqlite, ['-cmd', '.timeout 8000', controlDatabase, "SELECT data_root FROM accounts WHERE username='admin';"], { encoding: 'utf8' }).trim();
  if (!root) throw new Error('the administrator account has no content data root');
  // The server stores its data root relative to its own working directory
  // (the repository root), which is the parent of the web test directory.
  return resolve(process.cwd(), '..', root, 'eggui.sqlite3');
}

type BotPayload = {
  id: string;
  name: string;
  conversation_id: string;
  folder_id: string;
  state: string;
};

type Memory = { id: string; title: string; status: string };
type Proposal = {
  id: string;
  title: string;
  status: string;
  expires_at_ms?: number | null;
  stale_reason?: string | null;
};

function sqlText(value: string): string {
  return `'${value.replaceAll("'", "''")}'`;
}

function seed(sql: string): void {
  execFileSync(sqlite, ['-cmd', '.timeout 8000', adminDatabase(), sql], { stdio: 'pipe' });
}

async function createBot(request: APIRequestContext, name: string): Promise<BotPayload> {
  const created = await request.post('/api/v1/bots', { headers, data: { name } });
  expect(created.status()).toBe(201);
  return await created.json() as BotPayload;
}

async function createMemory(
  request: APIRequestContext,
  folderId: string,
  title: string,
  content: string
): Promise<Memory> {
  const created = await request.post('/api/v1/memories', {
    headers,
    data: {
      scope: 'project',
      folder_id: folderId,
      kind: 'fact',
      title,
      content,
      retrieval_keys: '',
      pinned: false,
      entities: []
    }
  });
  expect(created.status()).toBe(201);
  return await created.json() as Memory;
}

async function listMemories(request: APIRequestContext, folderId: string): Promise<Memory[]> {
  const response = await request.get(
    `/api/v1/memories?scope=project&folder_id=${folderId}&status=active`
  );
  expect(response.status()).toBe(200);
  return await response.json() as Memory[];
}

async function listProposals(
  request: APIRequestContext,
  botId: string,
  status: 'pending' | 'applied' | 'rejected' | 'expired'
): Promise<Proposal[]> {
  const response = await request.get(
    `/api/v1/bots/${botId}/memory-proposals?status=${status}`
  );
  expect(response.status()).toBe(200);
  const payload = await response.json() as { pending: number; proposals: Proposal[] };
  return payload.proposals;
}

type SeededProposals = {
  applyA: string;
  applyB: string;
  stale: string;
  rollbackCompanion: string;
  rejectA: string;
  rejectB: string;
  expired: string;
  pendingExpired: string;
};

function seedProposals(bot: BotPayload, targetMemoryId: string): SeededProposals {
  const stamp = Date.now();
  const now = stamp;
  const soon = now + 2 * 60 * 60 * 1000;
  const quote = "I'm your new bot";
  const ids: SeededProposals = {
    applyA: `a003-${stamp}-apply-a`,
    applyB: `a003-${stamp}-apply-b`,
    stale: `a003-${stamp}-stale`,
    rollbackCompanion: `a003-${stamp}-rollback-companion`,
    rejectA: `a003-${stamp}-reject-a`,
    rejectB: `a003-${stamp}-reject-b`,
    expired: `a003-${stamp}-expired`,
    pendingExpired: `a003-${stamp}-pending-expired`
  };
  const rows: Array<{
    id: string;
    action: 'promote' | 'supersede';
    target: string | null;
    title: string;
    content: string;
    hash: string;
    expires: number;
    status: 'pending' | 'expired';
    targetHash: string | null;
    staleReason: string | null;
    createdAt: number;
    resolvedAt: number | null;
  }> = [
    {
      id: ids.applyA,
      action: 'promote',
      target: null,
      title: 'Bulk apply candidate A',
      content: 'The release calendar moves to the first Monday of each month.',
      hash: `seed-apply-a-${stamp}`,
      expires: soon,
      status: 'pending',
      targetHash: null,
      staleReason: null,
      createdAt: now - 6_000,
      resolvedAt: null
    },
    {
      id: ids.applyB,
      action: 'promote',
      target: null,
      title: 'Bulk apply candidate B',
      content: 'The release checklist is reviewed on the Thursday before a release.',
      hash: `seed-apply-b-${stamp}`,
      expires: soon,
      status: 'pending',
      targetHash: null,
      staleReason: null,
      createdAt: now - 5_000,
      resolvedAt: null
    },
    {
      id: ids.stale,
      action: 'supersede',
      target: targetMemoryId,
      title: 'Stale target proposal',
      content: 'The release train moved to Thursdays after the target changed.',
      hash: `seed-stale-${stamp}`,
      expires: soon,
      status: 'pending',
      targetHash: 'deliberately-stale-target-hash',
      staleReason: null,
      createdAt: now - 4_000,
      resolvedAt: null
    },
    {
      id: ids.rollbackCompanion,
      action: 'promote',
      target: null,
      title: 'Rollback companion',
      content: 'This valid proposal must roll back with the stale item in its batch.',
      hash: `seed-rollback-${stamp}`,
      expires: soon,
      status: 'pending',
      targetHash: null,
      staleReason: null,
      createdAt: now - 3_000,
      resolvedAt: null
    },
    {
      id: ids.rejectA,
      action: 'promote',
      target: null,
      title: 'Reject candidate A',
      content: 'A candidate the owner rejects without writing memory.',
      hash: `seed-reject-a-${stamp}`,
      expires: soon,
      status: 'pending',
      targetHash: null,
      staleReason: null,
      createdAt: now - 2_000,
      resolvedAt: null
    },
    {
      id: ids.rejectB,
      action: 'promote',
      target: null,
      title: 'Reject candidate B',
      content: 'A second candidate the owner rejects in the same batch.',
      hash: `seed-reject-b-${stamp}`,
      expires: soon,
      status: 'pending',
      targetHash: null,
      staleReason: null,
      createdAt: now - 1_000,
      resolvedAt: null
    },
    {
      id: ids.expired,
      action: 'promote',
      target: null,
      title: 'Expired proposal',
      content: 'This proposal expired before the owner reviewed it.',
      hash: `seed-expired-${stamp}`,
      expires: now - 86_400_000,
      status: 'expired',
      targetHash: null,
      staleReason: 'Expired after 14 days.',
      createdAt: now - 120_000,
      resolvedAt: now - 86_400_000
    },
    {
      id: ids.pendingExpired,
      action: 'promote',
      target: null,
      title: 'Window elapsed proposal',
      content: 'This pending proposal is past its expiry window.',
      hash: `seed-pending-expired-${stamp}`,
      expires: now - 60_000,
      status: 'pending',
      targetHash: null,
      staleReason: 'The proposal window elapsed.',
      createdAt: now - 180_000,
      resolvedAt: null
    }
  ];
  const statements = rows.map(row => {
    const values = [
      sqlText(row.id),
      sqlText(bot.id),
      sqlText(bot.folder_id),
      sqlText(row.action),
      row.target ? sqlText(row.target) : 'NULL',
      sqlText(row.title),
      sqlText(row.content),
      sqlText('fact'),
      sqlText(''),
      sqlText('[]'),
      '4',
      '0.8',
      sqlText(quote),
      'NULL',
      sqlText('assistant'),
      sqlText('Agents 003 browser gate seed.'),
      '0',
      sqlText(row.status),
      sqlText(row.hash),
      String(row.createdAt),
      String(row.expires),
      row.targetHash ? sqlText(row.targetHash) : 'NULL',
      row.staleReason ? sqlText(row.staleReason) : 'NULL'
    ];
    return `INSERT INTO memory_proposals(id,bot_id,folder_id,action,target_memory_id,title,content,kind,retrieval_keys,entities_json,importance,confidence,evidence_quote,evidence_message_id,evidence_role,rationale,requires_owner,status,content_hash,created_at_ms,expires_at_ms,target_hash,stale_reason) VALUES(${values.join(',')});`;
  });
  seed(`BEGIN IMMEDIATE; ${statements.join('\n')} COMMIT;`);
  return ids;
}

function seedBatchProposal(bot: BotPayload, title: string, requiresOwner: boolean): string {
  const stamp = Date.now();
  const id = `a003-bulk-${stamp}-${Math.random().toString(16).slice(2, 8)}`;
  const quote = "I'm your new bot";
  const values = [
    sqlText(id), sqlText(bot.id), sqlText(bot.folder_id), sqlText('promote'), 'NULL',
    sqlText(title), sqlText(`${title} content.`), sqlText('fact'), sqlText(''), sqlText('[]'),
    '4', '0.8', sqlText(quote), 'NULL', sqlText('assistant'),
    sqlText('Protected batch confirmation fixture.'), requiresOwner ? '1' : '0',
    sqlText('pending'), sqlText(`seed-${id}`), String(stamp),
    String(stamp + 2 * 60 * 60 * 1000), 'NULL', 'NULL'
  ];
  seed(`INSERT INTO memory_proposals(id,bot_id,folder_id,action,target_memory_id,title,content,kind,retrieval_keys,entities_json,importance,confidence,evidence_quote,evidence_message_id,evidence_role,rationale,requires_owner,status,content_hash,created_at_ms,expires_at_ms,target_hash,stale_reason) VALUES(${values.join(',')});`);
  return id;
}

test.beforeEach(async ({ request }) => {
  await mkdir(evidence, { recursive: true });
  await request.patch('/api/v1/settings', {
    headers,
    data: {
      memory_enabled: true,
      memory_auto_capture: false,
      memory_sensitive_auto_capture: false
    }
  });
  const bots = await (await request.get('/api/v1/bots')).json() as BotPayload[];
  for (const bot of bots) {
    await request.delete(`/api/v1/bots/${bot.id}`, { headers: { Origin: origin } });
  }
  const notifications = await (await request.get(
    '/api/v1/notifications?limit=200&offset=0'
  )).json() as Array<{ id: string }>;
  for (const notification of notifications) {
    await request.delete(`/api/v1/notifications/${notification.id}`, {
      headers: { Origin: origin }
    });
  }
  const conversations = await (await request.get(
    '/api/v1/conversations?include_archived=true&limit=200&offset=0'
  )).json() as Array<{ id: string }>;
  for (const conversation of conversations) {
    await request.delete(`/api/v1/conversations/${conversation.id}`, {
      headers: { Origin: origin }
    });
  }
});

async function capturePanel(page: Page, panel: ReturnType<Page['locator']>, name: string): Promise<void> {
  await panel.evaluate(el => el.scrollIntoView({ block: 'start' }));
  await page.waitForTimeout(100);
  const box = await panel.boundingBox();
  expect(box).not.toBeNull();
  const viewport = page.viewportSize();
  expect(viewport).not.toBeNull();
  const top = Math.max(0, box!.y);
  const bottom = Math.min(viewport!.height, box!.y + box!.height);
  expect(box!.height).toBeLessThanOrEqual(viewport!.height);
  expect(bottom - top).toBeGreaterThan(box!.height - 2);
  await page.screenshot({
    path: resolve(evidence, name),
    clip: { x: box!.x, y: top, width: box!.width, height: bottom - top }
  });
}

test('proposal batches apply, roll back a stale item, reject and show expiry state with keyboard access', async ({ page, request }) => {
  test.setTimeout(180_000);
  await page.setViewportSize({ width: 1280, height: 2600 });
  const bot = await createBot(request, `Proposal gate bot ${Date.now()}`);
  const target = await createMemory(
    request,
    bot.folder_id,
    'Proposal target fixture',
    'The release train leaves on Fridays.'
  );
  const ids = seedProposals(bot, target.id);

  // The API lists the seeded queue before the page opens it.
  const pendingBefore = await listProposals(request, bot.id, 'pending');
  expect(pendingBefore.map(proposal => proposal.id)).toEqual(
    expect.arrayContaining([
      ids.applyA,
      ids.applyB,
      ids.stale,
      ids.rollbackCompanion,
      ids.rejectA,
      ids.rejectB,
      ids.pendingExpired
    ])
  );

  const expiredBatch = await request.post(`/api/v1/bots/${bot.id}/memory-proposals/bulk-apply`, {
    headers,
    data: { ids: [ids.applyA, ids.pendingExpired] }
  });
  expect(expiredBatch.status()).toBe(409);
  const expiredFailure = await expiredBatch.json() as { errors: Array<{ id: string; code: string }> };
  expect(expiredFailure.errors.some(error => error.id === ids.pendingExpired && error.code.includes('expired'))).toBe(true);
  expect((await listProposals(request, bot.id, 'pending')).map(item => item.id)).toEqual(
    expect.arrayContaining([ids.applyA, ids.pendingExpired])
  );
  expect((await listMemories(request, bot.folder_id)).some(memory => memory.title === 'Bulk apply candidate A')).toBe(false);

  await gotoSettings(page, 'bots');
  const memory = page.locator(`[data-bot-memory="${bot.id}"]`);
  await expect(memory).toBeVisible();
  await memory.getByRole('button', { name: `Show memory for ${bot.name}` }).click();
  const panel = memory.locator(`[data-bot-proposals="${bot.id}"]`);
  await expect(panel).toBeVisible();
  await expect(panel.locator('.bot-proposals-head .badge')).toHaveText('7 pending');

  // The pending filter shows the countdown, the expiring-soon badge and a
  // past-expiry row without a selection checkbox or an apply button.
  const applyA = panel.locator(`[data-proposal-id="${ids.applyA}"]`);
  const applyB = panel.locator(`[data-proposal-id="${ids.applyB}"]`);
  const stale = panel.locator(`[data-proposal-id="${ids.stale}"]`);
  const companion = panel.locator(`[data-proposal-id="${ids.rollbackCompanion}"]`);
  const rejectA = panel.locator(`[data-proposal-id="${ids.rejectA}"]`);
  const rejectB = panel.locator(`[data-proposal-id="${ids.rejectB}"]`);
  const pendingExpired = panel.locator(`[data-proposal-id="${ids.pendingExpired}"]`);
  await expect(applyA.locator('[data-proposal-expiry]')).toHaveText('Expires in 2h');
  await expect(applyA.locator('[data-proposal-expiring-soon]')).toHaveText('Expiring soon');
  await expect(pendingExpired.locator('[data-proposal-expired]')).toContainText('Expired');
  await expect(pendingExpired.locator('[data-proposal-stale-reason]')).toContainText(
    'The proposal window elapsed.'
  );
  await expect(pendingExpired.getByRole('checkbox')).toHaveCount(0);
  await expect(pendingExpired.getByRole('button', { name: /^Apply memory proposal/ })).toHaveCount(0);
  await expect(panel.getByRole('checkbox', { name: 'Select all unexpired pending proposals' }))
    .toHaveCount(1);
  await capturePanel(page, panel, '003-proposals-pending.png');

  // Select-all is keyboard operable and excludes the expired row.
  const selectAll = panel.getByRole('checkbox', {
    name: 'Select all unexpired pending proposals'
  });
  await selectAll.focus();
  await expect(selectAll).toBeFocused();
  await page.keyboard.press('Space');
  await expect(selectAll).toBeChecked();
  await expect(panel.getByText('6 selected', { exact: true })).toBeVisible();
  await page.keyboard.press('Space');
  await expect(selectAll).not.toBeChecked();
  await expect(panel.getByText('0 selected', { exact: true })).toBeVisible();

  // A valid batch applies through the confirmation dialog.
  const applyACheckbox = panel.getByRole('checkbox', {
    name: 'Select memory proposal Bulk apply candidate A'
  });
  await applyACheckbox.focus();
  await expect(applyACheckbox).toBeFocused();
  await page.keyboard.press('Space');
  await expect(applyACheckbox).toBeChecked();
  await panel.getByRole('checkbox', {
    name: 'Select memory proposal Bulk apply candidate B'
  }).check();
  await expect(panel.getByText('2 selected', { exact: true })).toBeVisible();
  const applyButton = panel.getByRole('button', {
    name: 'Apply selected memory proposals'
  });
  await expect(applyButton).toBeEnabled();
  await applyButton.focus();
  await expect(applyButton).toBeFocused();
  await page.keyboard.press('Enter');
  const applyDialog = page.getByRole('alertdialog');
  await expect(applyDialog).toBeVisible();
  await expect(applyDialog).toContainText('Apply 2 memory proposals?');
  await expect(applyDialog).toContainText('2 selected proposals will be applied.');
  await applyDialog.getByRole('button', { name: 'Apply 2 proposals' }).click();
  await expect(applyDialog).toHaveCount(0);
  await expect(applyA).toHaveCount(0, { timeout: 15_000 });
  await expect(applyB).toHaveCount(0);
  const activeAfterApply = await listMemories(request, bot.folder_id);
  expect(activeAfterApply.some(memory => memory.title === 'Bulk apply candidate A' && memory.status === 'active')).toBe(true);
  expect(activeAfterApply.some(memory => memory.title === 'Bulk apply candidate B' && memory.status === 'active')).toBe(true);
  await capturePanel(page, panel, '003-proposals-applied-batch.png');

  // A stale target rolls the whole selected batch back and shows the
  // per-item error without applying its valid companion.
  await expect(stale).toBeVisible();
  await panel.getByRole('checkbox', { name: 'Select memory proposal Stale target proposal' }).check();
  await panel.getByRole('checkbox', { name: 'Select memory proposal Rollback companion' }).check();
  await panel.getByRole('button', { name: 'Apply selected memory proposals' }).click();
  const rollbackDialog = page.getByRole('alertdialog');
  await expect(rollbackDialog).toContainText('Apply 2 memory proposals?');
  await rollbackDialog.getByRole('button', { name: 'Apply 2 proposals' }).click();
  await expect(stale.locator('[data-proposal-item-error]')).toHaveText(
    'proposal_target_changed: The target memory changed after this proposal was created.',
    { timeout: 15_000 }
  );
  const pendingAfterRollback = await listProposals(request, bot.id, 'pending');
  expect(pendingAfterRollback.map(proposal => proposal.id)).toEqual(
    expect.arrayContaining([ids.stale, ids.rollbackCompanion])
  );
  const activeAfterRollback = await listMemories(request, bot.folder_id);
  expect(activeAfterRollback.some(memory => memory.title === 'Rollback companion')).toBe(false);
  await capturePanel(page, panel, '003-proposals-stale-rollback.png');

  // Rejecting a batch changes no memory and resolves the selected rows.
  await panel.getByRole('checkbox', { name: 'Select memory proposal Stale target proposal' }).uncheck();
  await panel.getByRole('checkbox', { name: 'Select memory proposal Rollback companion' }).uncheck();
  await panel.getByRole('checkbox', { name: 'Select memory proposal Reject candidate A' }).check();
  await panel.getByRole('checkbox', { name: 'Select memory proposal Reject candidate B' }).check();
  await panel.getByRole('button', { name: 'Reject selected memory proposals' }).click();
  const rejectDialog = page.getByRole('alertdialog');
  await expect(rejectDialog).toContainText('Reject 2 memory proposals?');
  await expect(rejectDialog).toContainText('No memory is changed.');
  await rejectDialog.getByRole('button', { name: 'Reject 2 proposals' }).click();
  await expect(rejectA).toHaveCount(0, { timeout: 15_000 });
  await expect(rejectB).toHaveCount(0);
  const rejected = await listProposals(request, bot.id, 'rejected');
  expect(rejected.map(proposal => proposal.id)).toEqual(
    expect.arrayContaining([ids.rejectA, ids.rejectB])
  );
  const activeAfterReject = await listMemories(request, bot.folder_id);
  expect(activeAfterReject.some(memory => memory.title === 'Reject candidate A')).toBe(false);
  expect(activeAfterReject.some(memory => memory.title === 'Reject candidate B')).toBe(false);
  await capturePanel(page, panel, '003-proposals-rejected-batch.png');

  // The Expired filter renders the expired shadow row and its stale reason.
  await panel.locator('[data-proposal-filter="expired"]').click();
  const expiredRow = panel.locator(`[data-proposal-id="${ids.expired}"]`);
  await expect(expiredRow).toBeVisible({ timeout: 15_000 });
  await expect(expiredRow.locator('[data-proposal-expired]')).toContainText('Expired');
  await expect(expiredRow.locator('[data-proposal-stale-reason]')).toHaveText(
    'Expired after 14 days.'
  );
  await expect(expiredRow.getByRole('button', { name: /^Apply memory proposal/ })).toHaveCount(0);
  await capturePanel(page, panel, '003-proposals-expired.png');

  // Back on the pending queue, the panel passes an axe scan and exposes its
  // accessibility tree.
  await panel.locator('[data-proposal-filter="pending"]').click();
  await expect(panel.getByRole('checkbox', { name: 'Select all unexpired pending proposals' }))
    .toBeVisible();
  const scan = await new AxeBuilder({ page }).include(`[data-bot-proposals="${bot.id}"]`).analyze();
  expect(scan.violations).toEqual([]);
  const aria = await panel.ariaSnapshot();
  expect(aria).toContain('Memory proposals');
  expect(aria).toContain('Select all unexpired pending proposals');
  expect(aria).toContain('Apply selected memory proposals');
  expect(aria).toContain('Reject selected memory proposals');
  await writeFile(resolve(evidence, '003-proposals-aria.yml'), aria, 'utf8');
});

test('protected proposals require a count-bearing confirmation before a mixed batch applies', async ({ page, request }) => {
  test.setTimeout(180_000);
  const bot = await createBot(request, `Protected proposal bot ${Date.now()}`);
  const protectedId = seedBatchProposal(bot, 'Protected batch candidate', true);
  const ordinaryId = seedBatchProposal(bot, 'Ordinary batch candidate', false);
  const foreignBot = await createBot(request, `Foreign proposal bot ${Date.now()}`);
  const foreignId = seedBatchProposal(foreignBot, 'Foreign batch candidate', false);
  const foreignBatch = await request.post(`/api/v1/bots/${bot.id}/memory-proposals/bulk-apply`, {
    headers,
    data: { ids: [ordinaryId, foreignId] }
  });
  expect(foreignBatch.status()).toBe(409);
  const foreignFailure = await foreignBatch.json() as { errors: Array<{ id: string }> };
  expect(foreignFailure.errors.some(error => error.id === foreignId)).toBe(true);
  expect((await listProposals(request, bot.id, 'pending')).map(item => item.id)).toEqual(
    expect.arrayContaining([ordinaryId])
  );
  expect((await listMemories(request, bot.folder_id)).some(memory => memory.title === 'Ordinary batch candidate')).toBe(false);
  const requests: unknown[] = [];
  page.on('request', outgoing => {
    if (outgoing.url().endsWith(`/api/v1/bots/${bot.id}/memory-proposals/bulk-apply`)) {
      requests.push(outgoing.postDataJSON());
    }
  });

  await gotoSettings(page, 'bots');
  const memory = page.locator(`[data-bot-memory="${bot.id}"]`);
  await expect(memory).toBeVisible();
  await memory.getByRole('button', { name: `Show memory for ${bot.name}` }).click();
  const panel = memory.locator(`[data-bot-proposals="${bot.id}"]`);
  await expect(panel).toBeVisible();

  const protectedRow = panel.locator(`[data-proposal-id="${protectedId}"]`);
  const protectedCheckbox = protectedRow.getByRole('checkbox', {
    name: 'Select memory proposal Protected batch candidate'
  });
  await protectedCheckbox.focus();
  await expect(protectedCheckbox).toBeFocused();
  await page.keyboard.press('Space');
  await expect(protectedCheckbox).toBeChecked();
  await panel.getByRole('checkbox', {
    name: 'Select memory proposal Ordinary batch candidate'
  }).check();

  const apply = panel.getByRole('button', { name: 'Apply selected memory proposals' });
  await apply.click();
  const firstDialog = page.getByRole('alertdialog');
  await expect(firstDialog).toContainText('1 protected proposal');
  await expect(firstDialog).toContainText('As the owner, explicitly confirm');
  await firstDialog.getByRole('button', { name: 'Cancel' }).click();
  await expect(firstDialog).toHaveCount(0);
  expect(requests).toHaveLength(0);
  expect((await listProposals(request, bot.id, 'pending')).map(item => item.id)).toEqual(
    expect.arrayContaining([protectedId, ordinaryId])
  );

  await apply.click();
  const confirmation = page.getByRole('alertdialog');
  await expect(confirmation).toContainText('1 protected proposal');
  await confirmation.getByRole('button', { name: 'Confirm and apply 2 proposals' }).click();
  await expect(panel.locator(`[data-proposal-id="${protectedId}"]`)).toHaveCount(0, { timeout: 20_000 });
  await expect(panel.locator(`[data-proposal-id="${ordinaryId}"]`)).toHaveCount(0);
  expect(requests).toHaveLength(1);
  expect(requests[0]).toMatchObject({ confirm_protected: true });
  expect((requests[0] as { ids: string[] }).ids).toEqual(
    expect.arrayContaining([protectedId, ordinaryId])
  );
  const applied = await listProposals(request, bot.id, 'applied');
  expect(applied.map(item => item.id)).toEqual(expect.arrayContaining([protectedId, ordinaryId]));
});
