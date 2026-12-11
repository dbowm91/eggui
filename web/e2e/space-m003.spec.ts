import { readFileSync } from 'node:fs';
import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
/** The page actions live in one menu, so a spec opens it first. */
async function openPageAction(page: Page, name: string): Promise<void> {
  await page.getByRole('button', { name: 'More page actions' }).click();
  await page.getByRole('menuitem', { name, exact: true }).click();
}

async function openDetails(page: Page): Promise<void> {
  if (await page.locator('.space-details').count() > 0) return;
  await page.getByRole('button', { name: 'Details', exact: true }).click();
  await expect(page.locator('.space-details')).toBeVisible();
}

import { mockProviderUrl } from './test-config';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const mockRoot = mockProviderUrl.replace(/\/v1$/, '');
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/space/003/screenshots');
const attachmentFixtures = resolve(process.cwd(), 'e2e/fixtures/attachments');
const fixtureMcpServer = resolve(process.cwd(), 'e2e/fixture-mcp-server.mjs');
const saveShortcut = process.platform === 'darwin' ? 'Meta+s' : 'Control+s';

function attachmentFixture(name: string) {
  return readFileSync(resolve(attachmentFixtures, name));
}

async function createConnection(request: APIRequestContext, name: string) {
  const created = await request.post('/api/v1/connections', {
    headers,
    data: { name, base_url: mockProviderUrl }
  });
  expect(created.status()).toBe(201);
  return await created.json() as { id: string; name: string };
}

async function chooseModel(page: Page, connectionName: string, modelId: string) {
  await page.locator('.model-picker-trigger').click();
  const picker = page.locator('.model-picker-content');
  await expect(picker).toBeVisible();
  const connections = picker.locator('.model-picker-connections button');
  const connection = connections.filter({ hasText: connectionName }).first();
  await (await connection.count() ? connection : connections.first()).dispatchEvent('click');
  const option = picker.locator('.model-option').filter({ hasText: modelId }).first();
  await expect(option).toBeVisible({ timeout: 15_000 });
  await option.dispatchEvent('click');
  await expect(picker).toHaveCount(0);
}

async function createPage(page: Page, title: string, body: string): Promise<string> {
  await page.goto('/#/space/pages');
  await expect(page.getByRole('region', { name: 'Page tree' })).toBeVisible();
  await page.getByRole('button', { name: 'New page', exact: true }).click();
  const titleField = page.getByRole('textbox', { name: 'Page title' });
  const editor = page.getByRole('textbox', { name: 'Markdown editor' });
  await titleField.fill(title);
  await editor.fill(body);
  await page.keyboard.press(saveShortcut);
  await expect(page.getByText('Saved', { exact: true })).toBeVisible();
  await expect(editor).toHaveValue(body);
  const treeItem = page.getByRole('treeitem', { name: title, exact: true });
  await expect(treeItem).toBeVisible();
  const id = await treeItem.getAttribute('data-page-id');
  expect(id).toBeTruthy();
  return id!;
}

type PageRecord = {
  id: string;
  title: string;
  body_md: string;
  revision: number;
  last_refresh_at_ms: number | null;
};

type RevisionRecord = {
  revision: number;
  body_md: string;
  author_kind: string;
  source_run_id: string | null;
};

type ProposalRecord = {
  id: string;
  base_revision: number;
  title: string;
  body_md: string;
  rationale: string | null;
  status: string;
  created_by_run_id: string | null;
};

async function getPage(request: APIRequestContext, pageId: string): Promise<PageRecord> {
  const response = await request.get('/api/v1/pages/' + encodeURIComponent(pageId), { headers: { Origin: origin } });
  expect(response.status()).toBe(200);
  return await response.json() as PageRecord;
}

async function getSources(request: APIRequestContext, pageId: string) {
  const response = await request.get('/api/v1/pages/' + encodeURIComponent(pageId) + '/sources', { headers: { Origin: origin } });
  expect(response.status()).toBe(200);
  return await response.json() as Array<{ kind: string; ref: string; label: string | null }>;
}

async function getProposals(request: APIRequestContext, pageId: string, status?: string): Promise<ProposalRecord[]> {
  const suffix = status ? '?status=' + encodeURIComponent(status) : '';
  const response = await request.get('/api/v1/pages/' + encodeURIComponent(pageId) + '/proposals' + suffix, { headers: { Origin: origin } });
  expect(response.status()).toBe(200);
  return await response.json() as ProposalRecord[];
}

async function getRevisions(request: APIRequestContext, pageId: string): Promise<RevisionRecord[]> {
  const response = await request.get('/api/v1/pages/' + encodeURIComponent(pageId) + '/revisions?limit=50', { headers: { Origin: origin } });
  expect(response.status()).toBe(200);
  const result = await response.json() as RevisionRecord[] | { revisions?: RevisionRecord[]; items?: RevisionRecord[] };
  return Array.isArray(result) ? result : result.revisions ?? result.items ?? [];
}

async function waitForRun(request: APIRequestContext, runId: string) {
  await expect.poll(async () => {
    const response = await request.get('/api/v1/runs/' + encodeURIComponent(runId), { headers: { Origin: origin } });
    if (!response.ok()) return 'missing';
    return ((await response.json()) as { status: string }).status;
  }, { timeout: 90_000, intervals: [250, 500, 1000] }).toBe('completed');
}

async function enqueueRefresh(page: Page, request: APIRequestContext): Promise<string> {
  await page.locator('.page-refresh').getByRole('button', { name: 'Refresh now', exact: true }).click();
  const message = page.locator('.page-refresh-message');
  await expect(message).toContainText('Refresh enqueued.');
  const runLink = message.getByRole('link', { name: /^Open run / });
  await expect(runLink).toBeVisible();
  const href = await runLink.getAttribute('href');
  expect(href).toBeTruthy();
  const runId = decodeURIComponent(href!.split('/').pop()!);
  await waitForRun(request, runId);
  return runId;
}

test.beforeAll(async () => {
  await mkdir(evidence, { recursive: true });
});

test('Space M003 declares sources, refreshes and applies a proposal, suppresses no-change, and refuses a stale apply', async ({ page, request }) => {
  test.setTimeout(240_000);
  const run = Date.now().toString(36) + '-' + Math.random().toString(16).slice(2, 8);
  const pageTitle = 'M003 living page ' + run;
  const initialBody = '# M003 living status\n\nOwner baseline that the refresh will replace.';
  const appliedBody = '# M003 living status\n\nRefreshed from the declared sources.\n\nThe fixture sources confirm the current technical baseline.';
  const staleProposalBody = '# M003 living status\n\nA second source-backed candidate for the stale-apply check.';
  const manualBody = '# M003 living status\n\nManual owner edit wins over the stale proposal.';
  const connectionName = 'M003 refresh mock ' + run;
  const serverId = 'm003' + run.replace(/[^A-Za-z0-9]/g, '');
  const mcpRef = serverId + '/search_notes';
  const sourceUrl = 'https://example.com/m003-source-' + run;
  const pdfLabel = 'M003 PDF source';
  const urlLabel = 'M003 URL source';
  const mcpLabel = 'M003 approved MCP source';
  const fileName = 'm003-report-' + run + '.pdf';
  let pageId: string | null = null;
  let attachmentId: string | null = null;
  let serverCreated = false;

  await request.post(mockRoot + '/__test/reset');
  try {
    const connection = await createConnection(request, connectionName);
    const registered = await request.post('/api/v1/mcp/servers', {
      headers,
      data: {
        id: serverId,
        name: 'M003 fixture MCP',
        transport: 'stdio',
        command: 'node',
        args: [fixtureMcpServer],
        env: {},
        enabled: true
      }
    });
    expect(registered.status(), await registered.text()).toBe(201);
    serverCreated = true;
    const review = await request.post('/api/v1/mcp/servers/' + serverId + '/review', { headers });
    expect(review.status(), await review.text()).toBe(200);
    const reviewBody = await review.json() as { tools: Array<{ name: string; metadata_hash: string }> };
    const approvedTool = reviewBody.tools.find(candidate => candidate.name === 'search_notes');
    expect(approvedTool, 'the fixture MCP server exposes search_notes').toBeTruthy();
    const approval = await request.post(
      '/api/v1/mcp/servers/' + serverId + '/tools/search_notes/approve',
      { headers, data: { metadata_hash: approvedTool!.metadata_hash } }
    );
    expect(approval.status(), await approval.text()).toBe(200);

    const uploaded = await request.post('/api/v1/attachments', {
      headers: { Origin: origin, 'x-eggui-filename': fileName, 'Content-Type': 'application/pdf' },
      data: attachmentFixture('m003-report.pdf')
    });
    expect(uploaded.status()).toBe(201);
    const attachment = await uploaded.json() as { id: string };
    attachmentId = attachment.id;
    expect(attachment.id).toBeTruthy();

    // The Library attachment list only holds saved assets, so the upload is
    // saved into Library before it can be declared as a page source.
    const savedAsset = await request.post('/api/v1/library/assets', {
      headers,
      data: { attachment_id: attachment.id }
    });
    expect([200, 201]).toContain(savedAsset.status());

    pageId = await createPage(page, pageTitle, initialBody);
    await openDetails(page);
  await page.getByRole('button', { name: 'Ask about this page', exact: true }).click();
    await expect(page).toHaveURL(/#\/chat\/[^/?]+$/);
    await chooseModel(page, connection.name, 'page-refresh-model');
    await page.getByRole('link', { name: /^Page .*revision \d+$/ }).click();
    await expect(page).toHaveURL(/#\/space\/pages\//);
    await openDetails(page);

    const sources = page.locator('.page-sources');
    await expect(sources).toBeVisible();
    const sourceKind = sources.getByRole('combobox', { name: 'Source kind' });
    await sourceKind.selectOption('library_asset');
    const librarySelect = sources.getByRole('combobox', { name: 'Library attachment' });
    await expect(librarySelect).toBeEnabled();
    await librarySelect.selectOption(attachment.id);
    await sources.getByRole('textbox', { name: 'Source label (optional)' }).fill(pdfLabel);
    await sources.getByRole('button', { name: 'Add source', exact: true }).click();
    await expect(sources.locator('.page-source-list li')).toHaveCount(1);

    await sourceKind.selectOption('url');
    await sources.getByRole('textbox', { name: 'Source URL' }).fill(sourceUrl);
    await sources.getByRole('textbox', { name: 'Source label (optional)' }).fill(urlLabel);
    await sources.getByRole('button', { name: 'Add source', exact: true }).click();
    await expect(sources.locator('.page-source-list li')).toHaveCount(2);

    await sourceKind.selectOption('mcp_tool');
    const mcpSelect = sources.getByRole('combobox', { name: 'Approved MCP tool' });
    await expect(mcpSelect).toBeEnabled();
    await mcpSelect.selectOption(mcpRef);
    await sources.getByRole('textbox', { name: 'Source label (optional)' }).fill(mcpLabel);
    await sources.getByRole('button', { name: 'Add source', exact: true }).click();
    await expect(sources.locator('.page-source-list li')).toHaveCount(3);
    await expect(sources).toContainText('Library file · ' + pdfLabel);
    await expect(sources).toContainText('URL · ' + urlLabel);
    await expect(sources).toContainText('MCP tool · ' + mcpLabel);
    await expect(sources.locator('.page-source-list code').filter({ hasText: attachment.id })).toHaveCount(1);
    await expect(sources.locator('.page-source-list code').filter({ hasText: sourceUrl })).toHaveCount(1);
    await expect(sources.locator('.page-source-list code').filter({ hasText: mcpRef })).toHaveCount(1);
    const declaredSources = await getSources(request, pageId);
    expect(declaredSources).toHaveLength(3);
    expect(declaredSources).toEqual(expect.arrayContaining([
      expect.objectContaining({ kind: 'library_asset', ref: attachment.id, label: pdfLabel }),
      expect.objectContaining({ kind: 'url', ref: sourceUrl, label: urlLabel }),
      expect.objectContaining({ kind: 'mcp_tool', ref: mcpRef, label: mcpLabel })
    ]));
    await page.screenshot({ path: resolve(evidence, 'space-m003-three-declared-sources-' + run + '.png'), fullPage: true });

    await openDetails(page);
    await enqueueRefresh(page, request);
    await expect.poll(async () => (await getProposals(request, pageId!, 'pending')).length, {
      timeout: 45_000,
      intervals: [250, 500, 1000]
    }).toBe(1);
    const firstProposal = (await getProposals(request, pageId!, 'pending'))[0];
    expect(firstProposal.status).toBe('pending');
    expect(firstProposal.base_revision).toBe((await getPage(request, pageId)).revision);
    expect(firstProposal.body_md).toBe(appliedBody);
    expect(firstProposal.rationale).toBeTruthy();
    await page.reload();
    await openDetails(page);
    const inbox = page.locator('.page-proposals');
    const firstCard = inbox.getByRole('article', { name: 'Proposal: ' + firstProposal.title });
    await expect(firstCard).toBeVisible();
    await expect(firstCard.locator('.page-proposal-rationale')).toContainText(firstProposal.rationale!);
    // The diff renders every changed line, so each assertion names the line
    // it means instead of the whole set.
    await expect(firstCard.locator('.page-diff-line--added').filter({ hasText: 'The fixture sources confirm the current technical baseline.' })).toContainText('The fixture sources confirm the current technical baseline.');
    await expect(firstCard.locator('.page-diff-line--removed').filter({ hasText: 'Owner baseline that the refresh will replace.' })).toContainText('Owner baseline that the refresh will replace.');
    await page.screenshot({ path: resolve(evidence, 'space-m003-pending-proposal-diff-' + run + '.png'), fullPage: true });

    const revisionsBeforeApply = await getRevisions(request, pageId);
    await expect(firstCard.getByRole('button', { name: 'Apply', exact: true })).toBeEnabled();
    await firstCard.getByRole('button', { name: 'Apply', exact: true }).click();
    await expect(inbox.getByText('No pending proposals.', { exact: true })).toBeVisible();
    const afterApply = await getPage(request, pageId);
    expect(afterApply.body_md).toBe(appliedBody);
    expect(afterApply.revision).toBe(firstProposal.base_revision + 1);
    const revisionsAfterApply = await getRevisions(request, pageId);
    expect(revisionsAfterApply).toHaveLength(revisionsBeforeApply.length + 1);
    const attributedRevision = revisionsAfterApply.find(revision => revision.revision === afterApply.revision);
    expect(attributedRevision).toMatchObject({ author_kind: 'agent', body_md: appliedBody, source_run_id: firstProposal.created_by_run_id });
    expect(attributedRevision?.source_run_id).toBeTruthy();
    await page.reload();
    await expect(page.getByRole('textbox', { name: 'Markdown editor' })).toHaveValue(appliedBody);
    await openPageAction(page, 'Revisions');
    await openDetails(page);
    const revisionList = page.locator('.space-revision-list');
    await expect(revisionList).toBeVisible();
    const agentRevision = revisionList.locator('li').filter({ hasText: 'agent' });
    await expect(agentRevision).toHaveCount(1);
    await expect(agentRevision).toContainText('Revision ' + afterApply.revision);
    await expect(agentRevision.locator('.space-agent-badge')).toHaveText('agent');
    await page.screenshot({ path: resolve(evidence, 'space-m003-applied-agent-revision-' + run + '.png'), fullPage: true });

    const firstRefreshAt = afterApply.last_refresh_at_ms;
    expect(firstRefreshAt).not.toBeNull();
    await openDetails(page);
    await enqueueRefresh(page, request);
    await expect.poll(async () => (await getPage(request, pageId!)).last_refresh_at_ms, {
      timeout: 45_000,
      intervals: [250, 500, 1000]
    }).toBeGreaterThan(firstRefreshAt!);
    const afterNoChange = await getPage(request, pageId);
    expect(afterNoChange.body_md).toBe(appliedBody);
    expect(afterNoChange.revision).toBe(afterApply.revision);
    expect(await getProposals(request, pageId, 'pending')).toHaveLength(0);
    expect(await getRevisions(request, pageId)).toHaveLength(revisionsAfterApply.length);
    await page.reload();
    await openDetails(page);
    const refreshedSummary = page.locator('.space-refresh-summary');
    await expect(refreshedSummary).toContainText(new Date(afterNoChange.last_refresh_at_ms!).toLocaleString());
    await expect(page.locator('.page-proposals').getByText('No pending proposals.', { exact: true })).toBeVisible();
    await page.screenshot({ path: resolve(evidence, 'space-m003-no-change-refresh-' + run + '.png'), fullPage: true });

    await openDetails(page);
    await enqueueRefresh(page, request);
    await expect.poll(async () => (await getProposals(request, pageId!, 'pending')).length, {
      timeout: 45_000,
      intervals: [250, 500, 1000]
    }).toBe(1);
    const staleProposal = (await getProposals(request, pageId, 'pending'))[0];
    expect(staleProposal.body_md).toBe(staleProposalBody);
    expect(staleProposal.base_revision).toBe(afterNoChange.revision);
    await page.reload();
    await openDetails(page);
    const staleCard = page.locator('.page-proposals').getByRole('article', { name: 'Proposal: ' + staleProposal.title });
    await expect(staleCard).toBeVisible();
    await page.screenshot({ path: resolve(evidence, 'space-m003-proposal-before-owner-edit-' + run + '.png'), fullPage: true });

    // Save in a second Space tab so this tab still offers Apply and can exercise
    // the server's atomic 409 check instead of the UI's local stale-button guard.
    const ownerPage = await page.context().newPage();
    await ownerPage.goto('/#/space/pages/' + encodeURIComponent(pageId));
    await expect(ownerPage.getByRole('region', { name: 'Space' })).toBeVisible();
    const ownerEditor = ownerPage.getByRole('textbox', { name: 'Markdown editor' });
    await ownerEditor.fill(manualBody);
    await ownerPage.keyboard.press(saveShortcut);
    await expect(ownerPage.getByText('Saved', { exact: true })).toBeVisible();
    const afterManualEdit = await getPage(request, pageId);
    expect(afterManualEdit.body_md).toBe(manualBody);
    expect(afterManualEdit.revision).toBe(staleProposal.base_revision + 1);
    const revisionsAfterManualEdit = await getRevisions(request, pageId);
    expect(revisionsAfterManualEdit).toHaveLength(revisionsAfterApply.length + 1);
    await ownerPage.screenshot({ path: resolve(evidence, 'space-m003-owner-edit-before-stale-apply-' + run + '.png'), fullPage: true });
    await ownerPage.close();

    const applyButton = staleCard.getByRole('button', { name: 'Apply', exact: true });
    await expect(applyButton).toBeEnabled();
    await applyButton.click();
    const refusal = page.locator('.page-proposal-error[role="alert"]');
    await expect(refusal).toBeVisible();
    const refusalText = (await refusal.innerText()).trim();
    expect(refusalText).not.toBe('');
    if (refusalText.includes('page_proposal_stale')) expect(refusalText).toContain('page_proposal_stale');
    else expect(refusalText).toMatch(/proposal|apply|stale|revision|changed|conflict|refus/i);
    await expect.poll(async () => (await getProposals(request, pageId!, 'pending')).length, {
      timeout: 15_000,
      intervals: [250, 500, 1000]
    }).toBe(0);
    const finalPage = await getPage(request, pageId);
    expect(finalPage.body_md).toBe(manualBody);
    expect(finalPage.body_md).not.toBe(staleProposal.body_md);
    expect(finalPage.revision).toBe(afterManualEdit.revision);
    const allProposals = await getProposals(request, pageId);
    expect(allProposals.find(proposal => proposal.id === staleProposal.id)?.status).toBe('superseded');
    const finalRevisions = await getRevisions(request, pageId);
    expect(finalRevisions).toHaveLength(revisionsAfterManualEdit.length);
    expect(finalRevisions.filter(revision => revision.author_kind === 'agent')).toHaveLength(1);
    await page.screenshot({ path: resolve(evidence, 'space-m003-stale-proposal-refused-' + run + '.png'), fullPage: true });

    await sources.getByRole('button', { name: 'Remove source ' + urlLabel, exact: true }).click();
    await expect(sources.locator('.page-source-list li')).toHaveCount(2);
    await expect(sources).not.toContainText(sourceUrl);
    const remainingSources = await getSources(request, pageId);
    expect(remainingSources).toHaveLength(2);
    expect(remainingSources.some(source => source.kind === 'url' && source.ref === sourceUrl)).toBe(false);
    await page.screenshot({ path: resolve(evidence, 'space-m003-source-removed-' + run + '.png'), fullPage: true });
  } finally {
    if (pageId) {
      const cleanupSources = [
        ['library_asset', attachmentId],
        ['url', sourceUrl],
        ['mcp_tool', mcpRef]
      ] as const;
      for (const [kind, ref] of cleanupSources) {
        if (ref) await request.delete('/api/v1/pages/' + encodeURIComponent(pageId) + '/sources/' + kind + '/' + encodeURIComponent(ref), { headers: { Origin: origin } });
      }
    }
    if (serverCreated) await request.delete('/api/v1/mcp/servers/' + serverId, { headers: { Origin: origin } });
  }
});

test('Space M003 schedule control displays the created task', async ({ page, request }) => {
  test.setTimeout(120_000);
  const run = Date.now().toString(36) + '-' + Math.random().toString(16).slice(2, 8);
  const pageTitle = 'M003 scheduled page ' + run;
  await createPage(page, pageTitle, '# M003 scheduled page\n\nSchedule fixture.');

  // A refresh run and a scheduled task both need a model. The model picker
  // lives in the chat composer, so the owner picks it on the page chat and
  // comes back to the page.
  const connection = await createConnection(request, 'M003 schedule mock ' + run);
  await openDetails(page);
  await page.getByRole('button', { name: 'Ask about this page', exact: true }).click();
  await expect(page).toHaveURL(/#\/chat\/[^/?]+$/);
  await chooseModel(page, connection.name, 'fixture-model');
  await page.getByRole('link', { name: /^Page .*revision \d+$/ }).click();
  await expect(page).toHaveURL(/#\/space\/pages\//);
  await openDetails(page);

  const sources = page.locator('.page-sources');
  await sources.getByRole('combobox', { name: 'Source kind' }).selectOption('url');
  await sources.getByRole('textbox', { name: 'Source URL' }).fill('https://example.com/m003-scheduled-' + run);
  await sources.getByRole('button', { name: 'Add source', exact: true }).click();
  await expect(sources.locator('.page-source-list li')).toHaveCount(1);

  const refresh = page.locator('.page-refresh');
  await refresh.getByRole('button', { name: 'Schedule refresh', exact: true }).click();
  await expect(refresh.getByRole('status')).toContainText('Scheduled refresh task created.');
  const taskLine = refresh.locator('.page-refresh-meta');
  await expect(taskLine).toContainText('Task created in this session:');
  const taskId = (await taskLine.locator('code').innerText()).trim();
  expect(taskId).not.toBe('');
  await page.screenshot({ path: resolve(evidence, 'space-m003-schedule-created-' + run + '.png'), fullPage: true });

  await refresh.getByRole('button', { name: 'Remove schedule', exact: true }).click();
  await expect(refresh.getByRole('status')).toContainText('Scheduled refresh removed.');
});

test('Space M003 global switch is browser-visible and leaves explicit Refresh now working', async ({ page, request }) => {
  test.setTimeout(180_000);
  const run = Date.now().toString(36) + '-' + Math.random().toString(16).slice(2, 8);
  const pageTitle = 'M003 switch page ' + run;

  // The gate owns the global switch. A previous run left it on, so the
  // starting state is set explicitly instead of being assumed.
  const off = await request.patch('/api/v1/settings', { headers, data: { space_refresh_enabled: false } });
  expect(off.ok()).toBe(true);

  await page.goto('/#/space/pages');
  await expect(page.getByRole('region', { name: 'Page tree' })).toBeVisible();
  const pageId = await createPage(page, pageTitle, '# M003 switch page\n\nSwitch fixture.');

  // The refresh needs a model. The picker lives in the chat composer, so the
  // owner picks it on the page chat and comes back to the page.
  const connection = await createConnection(request, 'M003 switch mock ' + run);
  await openDetails(page);
  await page.getByRole('button', { name: 'Ask about this page', exact: true }).click();
  await expect(page).toHaveURL(/#\/chat\/[^/?]+$/);
  await chooseModel(page, connection.name, 'page-refresh-model');
  await page.getByRole('link', { name: /^Page .*revision \d+$/ }).click();
  await expect(page).toHaveURL(/#\/space\/pages\//);
  await openDetails(page);

  const sources = page.locator('.page-sources');
  await sources.getByRole('combobox', { name: 'Source kind' }).selectOption('url');
  await sources.getByRole('textbox', { name: 'Source URL' }).fill('https://example.com/m003-switch-' + run);
  await sources.getByRole('button', { name: 'Add source', exact: true }).click();
  await expect(sources.locator('.page-source-list li')).toHaveCount(1);

  // The global switch starts off, so the page says the scheduled path is unavailable.
  const refresh = page.locator('.page-refresh');
  await expect(refresh.locator('.page-refresh-switch-off')).toContainText('Scheduled refresh is off globally.');

  // A manual refresh is an explicit owner action and is never gated by the switch.
  await refresh.getByRole('button', { name: 'Refresh now', exact: true }).click();
  await expect(refresh.locator('.page-refresh-message')).toContainText('Refresh enqueued.');

  // The owner-facing switch is the browser-visible control for the scheduled path.
  // It lives in the Data & schedule tab, so the owner opens that tab.
  await page.goto('/#/settings/data');
  const toggle = page.getByRole('checkbox', { name: 'Allow scheduled page refresh' });
  await expect(toggle).not.toBeChecked();
  await toggle.click();
  await expect(toggle).toBeChecked({ timeout: 15_000 });

  await page.goto('/#/space/pages/' + encodeURIComponent(pageId));
  await openDetails(page);
  // Anchor on a positive state first, so the negative assertion cannot pass vacuously.
  const refreshed = page.locator('.page-refresh');
  await expect(refreshed.getByRole('button', { name: 'Refresh now', exact: true })).toBeVisible();
  await expect(refreshed.locator('.page-refresh-switch-off')).toHaveCount(0);
  await page.screenshot({ path: resolve(evidence, 'space-m003-global-switch-on-' + run + '.png'), fullPage: true });

  // The switch is left as it was found, so the next run starts from the
  // same state.
  await page.goto('/#/settings/data');
  await expect(toggle).toBeChecked();
  await toggle.click();
  await expect(toggle).not.toBeChecked({ timeout: 15_000 });
});
