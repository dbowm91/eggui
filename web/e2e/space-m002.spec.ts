import { readFileSync } from 'node:fs';
import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Locator, type Page } from '@playwright/test';
/** The page actions live in one menu, so a spec opens it first. */
async function openPageAction(page: Page, name: string): Promise<void> {
  await page.getByRole('button', { name: 'More page actions' }).click();
  await page.getByRole('menuitem', { name, exact: true }).click();
}

/**
 * The chat's work panel closes itself when the conversation reloads after a
 * run, so the gate opens it again before it reads what is inside it.
 */
async function openWorkPanel(panel: Locator): Promise<void> {
  if (!(await panel.evaluate(element => element.hasAttribute('open')))) {
    await panel.locator('summary').click();
  }
  await expect(panel.getByRole('region', { name: 'Steps' })).toBeVisible();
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
const evidence = resolve(process.cwd(), '../plans/closure/space/002/screenshots');
const attachmentFixtures = resolve(process.cwd(), 'e2e/fixtures/attachments');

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

test.beforeAll(async () => {
  await mkdir(evidence, { recursive: true });
});

test('Space M002 page chat authors a revision and links back to Space', async ({ page, request }) => {
  test.setTimeout(180_000);
  const run = Date.now().toString(36) + '-' + Math.random().toString(16).slice(2, 8);
  const pageTitle = 'M002 page chat ' + run;
  const initialBody = '# Project status\n\nOwner draft line to replace.';
  const updatedBody = '# Project status\n\nAgent update from page-tool-model.';
  const answer = 'M002 page-tool-model completed the section replacement.';
  const connectionName = 'M002 mock ' + run;
  const saveShortcut = process.platform === 'darwin' ? 'Meta+s' : 'Control+s';

  await request.post(mockRoot + '/__test/reset');
  await createConnection(request, connectionName);
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.goto('/#/space/pages');
  await expect(page.getByRole('region', { name: 'Page tree' })).toBeVisible();

  // Create and save the owner-authored page through the Space editor.
  await page.getByRole('button', { name: 'New page', exact: true }).click();
  const titleField = page.getByRole('textbox', { name: 'Page title' });
  const editor = page.getByRole('textbox', { name: 'Markdown editor' });
  await titleField.fill(pageTitle);
  await editor.fill(initialBody);
  await page.keyboard.press(saveShortcut);
  await expect(page.getByText('Saved', { exact: true })).toBeVisible();
  await expect(titleField).toHaveValue(pageTitle);
  await expect(editor).toHaveValue(initialBody);

  const pageItem = page.getByRole('treeitem', { name: pageTitle, exact: true });
  await expect(pageItem).toBeVisible();
  const pageId = await pageItem.getAttribute('data-page-id');
  expect(pageId).toBeTruthy();
  const pageResponse = await request.get('/api/v1/pages/' + encodeURIComponent(pageId!), { headers: { Origin: origin } });
  expect(pageResponse.status()).toBe(200);
  const initialPage = await pageResponse.json() as { revision: number };

  // The page action creates an ordinary page-scoped chat; its chip links back to Space.
  await openDetails(page);
  await page.getByRole('button', { name: 'Ask about this page', exact: true }).click();
  await expect(page).toHaveURL(/#\/chat\/[^/?]+$/);
  const chatId = decodeURIComponent(page.url().split('#/chat/')[1]?.split(/[?#]/, 1)[0] ?? '');
  expect(chatId).toBeTruthy();
  const pageChip = page.getByRole('link', {
    name: 'Page ' + pageTitle + ', revision ' + initialPage.revision,
    exact: true
  });
  await expect(pageChip).toBeVisible({ timeout: 30_000 });
  await expect(pageChip).toHaveAttribute('href', '#/space/pages/' + encodeURIComponent(pageId!) + '?chat=' + encodeURIComponent(chatId));
  await expect(page.locator('#sidebar-recents-list [data-conversation-id="' + chatId + '"]')).toHaveCount(0);
  await chooseModel(page, connectionName, 'page-tool-model');
  await page.screenshot({ path: resolve(evidence, 'space-m002-page-chat-chip-' + run + '.png'), fullPage: true });

  // Follow the chip to the page and back to its chat before sending the tool request.
  await pageChip.click();
  await expect(page).toHaveURL(/#\/space\/pages\//);
  await expect(page.getByRole('region', { name: 'Space' })).toBeVisible();
  await expect(titleField).toHaveValue(pageTitle);
  await expect(editor).toHaveValue(initialBody);
  await page.getByRole('link', { name: 'Open page chat', exact: true }).click();
  await expect(page).toHaveURL(new RegExp('#\\/chat\\/' + chatId + '$'));
  await expect(pageChip).toBeVisible();

  const prompt = 'Replace the Project status section on this page. M002 target page id: ' + pageId
    + '; expected page revision: ' + initialPage.revision + '. Remove the owner draft line and add an agent update.';
  await page.locator('#message-draft').fill(prompt);
  await page.getByRole('button', { name: 'Send message' }).click();

  const assistantTurn = page.locator('.message--assistant').last();
  await expect(assistantTurn).toContainText(answer, { timeout: 45_000 });
  const workPanel = assistantTurn.locator('.work-panel');
  await expect(workPanel).toBeVisible();
  await workPanel.locator('summary').click();
  await expect(workPanel.getByRole('region', { name: 'Steps' })).toBeVisible();
  expect(await workPanel.locator('.work-events li').count()).toBeGreaterThan(0);

  // The mock fixture must discover page before invoking the merged page wire.
  const advertisedResponse = await request.get(mockRoot + '/__test/advertised-tools');
  expect(advertisedResponse.status()).toBe(200);
  expect(await advertisedResponse.json()).toEqual(expect.arrayContaining(['tool_search', 'page']));

  // Returning via the chip reloads Space at the agent-written head revision.
  await pageChip.click();
  await expect(page).toHaveURL(/#\/space\/pages\//);
  await expect(titleField).toHaveValue(pageTitle);
  await expect(editor).toHaveValue(updatedBody, { timeout: 30_000 });
  await page.screenshot({ path: resolve(evidence, 'space-m002-page-after-agent-write-' + run + '.png'), fullPage: true });

  // Revision conflicts are covered by the server-side stale-revision test, not forced here.
  await openPageAction(page, 'Revisions');
  await openDetails(page);
  const revisions = page.locator('.space-revision-list');
  await expect(revisions).toBeVisible();
  const agentRevision = revisions.locator('li').filter({ hasText: 'agent' });
  await expect(agentRevision).toHaveCount(1);
  await expect(agentRevision.locator('.space-agent-badge')).toHaveText('agent');
  const diffButton = agentRevision.getByRole('button', { name: /Show diff for revision/ });
  await diffButton.click();
  const diff = page.getByRole('region', { name: /Diff for revision/ });
  await expect(diff).toBeVisible();
  await expect(diff.locator('.space-diff-line--added')).toContainText('Agent update from page-tool-model.');
  await expect(diff.locator('.space-diff-line--removed')).toContainText('Owner draft line to replace.');
  await page.screenshot({ path: resolve(evidence, 'space-m002-agent-revision-diff-' + run + '.png'), fullPage: true });
  await expect(page.locator('#sidebar-recents-list [data-conversation-id="' + chatId + '"]')).toHaveCount(0);
});

test('Space M002 page tools read, append, attach and report a stale-write conflict across page-chat turns', async ({ page, request }) => {
  test.setTimeout(180_000);
  const run = Date.now().toString(36) + '-' + Math.random().toString(16).slice(2, 8);
  const pageTitle = 'M002 tool flow ' + run;
  const connectionName = 'M002 flow mock ' + run;
  const initialBody = '# M002 tool flow\n\nOwner-authored starting point.';
  const appendedSection = '## Agent appendix\n\nAppended exactly once by page-tool-flow-model.';
  const appendedBody = initialBody + '\n\n' + appendedSection;
  const ownerOnlyLine = 'Owner manual edit after the agent append.';
  const manualBody = appendedBody + '\n\n' + ownerOnlyLine;
  const fileName = 'm002-page-flow-' + run + '.md';
  const saveShortcut = process.platform === 'darwin' ? 'Meta+s' : 'Control+s';
  const answerFor = (action: string) => 'M002 page-tool-flow-model ' + action + ' completed.';

  await request.post(mockRoot + '/__test/reset');
  await createConnection(request, connectionName);
  const uploaded = await request.post('/api/v1/attachments', {
    headers: { Origin: origin, 'x-eggui-filename': fileName, 'Content-Type': 'text/markdown' },
    data: attachmentFixture('notes.md')
  });
  expect(uploaded.status()).toBe(201);
  const attachment = await uploaded.json() as { id: string };
  expect(attachment.id).toBeTruthy();

  // The page attach tool references a Library file, so the upload is saved
  // into Library before the agent can attach it to the page.
  const savedAsset = await request.post('/api/v1/library/assets', {
    headers,
    data: { attachment_id: attachment.id }
  });
  expect([200, 201]).toContain(savedAsset.status());

  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.goto('/#/space/pages');
  await expect(page.getByRole('region', { name: 'Page tree' })).toBeVisible();
  await page.getByRole('button', { name: 'New page', exact: true }).click();
  const titleField = page.getByRole('textbox', { name: 'Page title' });
  const editor = page.getByRole('textbox', { name: 'Markdown editor' });
  await titleField.fill(pageTitle);
  await editor.fill(initialBody);
  await page.keyboard.press(saveShortcut);
  await expect(page.getByText('Saved', { exact: true })).toBeVisible();
  await expect(editor).toHaveValue(initialBody);

  const pageItem = page.getByRole('treeitem', { name: pageTitle, exact: true });
  await expect(pageItem).toBeVisible();
  const pageId = await pageItem.getAttribute('data-page-id');
  expect(pageId).toBeTruthy();
  const getPage = async () => {
    const response = await request.get('/api/v1/pages/' + encodeURIComponent(pageId!), { headers: { Origin: origin } });
    expect(response.status()).toBe(200);
    return await response.json() as { revision: number; body_md: string };
  };
  const initialPage = await getPage();
  expect(initialPage.body_md).toBe(initialBody);

  await openDetails(page);
  await page.getByRole('button', { name: 'Ask about this page', exact: true }).click();
  await expect(page).toHaveURL(/#\/chat\/[^/?]+$/);
  const chatId = decodeURIComponent(page.url().split('#/chat/')[1]?.split(/[?#]/, 1)[0] ?? '');
  expect(chatId).toBeTruthy();
  const pageChip = () => page.getByRole('link', { name: /^Page .*revision \d+$/ });
  await expect(pageChip()).toBeVisible({ timeout: 30_000 });
  await chooseModel(page, connectionName, 'page-tool-flow-model');
  await page.screenshot({ path: resolve(evidence, 'space-m002-flow-page-chat-' + run + '.png'), fullPage: true });

  const sendFlowTurn = async (action: string, expectedRevision: number) => {
    const attachmentDirective = action === 'attach' ? '; M002 target attachment id: ' + attachment.id : '';
    const prompt = 'M002 page flow action: ' + action + '; M002 target page id: ' + pageId
      + '; expected page revision: ' + expectedRevision + attachmentDirective + '. Follow the requested page operation.';
    await page.locator('#message-draft').fill(prompt);
    await page.getByRole('button', { name: 'Send message' }).click();
    const assistantTurn = page.locator('.message--assistant').filter({ hasText: answerFor(action) }).last();
    await expect(assistantTurn).toContainText(answerFor(action), { timeout: 45_000 });
    const workPanel = assistantTurn.locator('.work-panel');
    await expect(workPanel).toBeVisible();
    await workPanel.locator('summary').click();
    await expect(workPanel.getByRole('region', { name: 'Steps' })).toBeVisible();
    const events = workPanel.locator('.work-events li');
    await expect(events.last()).toBeVisible();
    return { assistantTurn, workPanel, events };
  };

  // The first chat turn reads, and the second turn proves the same page chat remains usable.
  const readTurn = await sendFlowTurn('read', initialPage.revision);
  expect(await readTurn.events.count()).toBeGreaterThan(0);
  await expect(readTurn.events.last()).toContainText(/page|read/i);
  await page.screenshot({ path: resolve(evidence, 'space-m002-flow-read-event-' + run + '.png'), fullPage: true });
  await pageChip().click();
  await expect(page).toHaveURL(/#\/space\/pages\//);
  await expect(editor).toHaveValue(initialBody);
  await page.getByRole('link', { name: 'Open page chat', exact: true }).click();
  await expect(page).toHaveURL(new RegExp('#\\/chat\\/' + chatId + '$'));

  const appendTurn = await sendFlowTurn('append', initialPage.revision);
  await expect(appendTurn.assistantTurn).toContainText(answerFor('append'));
  const afterAppend = await getPage();
  expect(afterAppend.body_md).toBe(appendedBody);
  expect(afterAppend.revision).toBe(initialPage.revision + 1);
  await pageChip().click();
  await expect(page).toHaveURL(/#\/space\/pages\//);
  await expect(editor).toHaveValue(appendedBody);
  await openPageAction(page, 'Revisions');
  await openDetails(page);
  const revisions = page.locator('.space-revision-list');
  await expect(revisions).toBeVisible();
  const agentRevision = revisions.locator('li').filter({ hasText: 'agent' });
  await expect(agentRevision).toHaveCount(1);
  await expect(agentRevision).toContainText('Revision ' + afterAppend.revision);
  await expect(agentRevision.locator('.space-agent-badge')).toHaveText('agent');
  await page.screenshot({ path: resolve(evidence, 'space-m002-flow-agent-append-' + run + '.png'), fullPage: true });
  await page.getByRole('link', { name: 'Open page chat', exact: true }).click();
  await expect(page).toHaveURL(new RegExp('#\\/chat\\/' + chatId + '$'));
  await expect(page.locator('.message--assistant').filter({ hasText: answerFor('read') })).toHaveCount(1);
  await expect(page.locator('.message--assistant').filter({ hasText: answerFor('append') })).toHaveCount(1);

  await sendFlowTurn('attach', afterAppend.revision);
  const afterAttach = await getPage();
  expect(afterAttach.revision).toBe(afterAppend.revision);
  expect(afterAttach.body_md).toBe(appendedBody);
  await pageChip().click();
  await expect(page).toHaveURL(/#\/space\/pages\//);
  await openDetails(page);
  await expect(page.getByRole('heading', { name: 'Files (1)', exact: true })).toBeVisible();
  await expect(page.locator('.space-asset-list').getByText(fileName, { exact: true })).toBeVisible();
  await page.screenshot({ path: resolve(evidence, 'space-m002-flow-attached-library-file-' + run + '.png'), fullPage: true });
  await page.getByRole('link', { name: 'Open page chat', exact: true }).click();
  await expect(page).toHaveURL(new RegExp('#\\/chat\\/' + chatId + '$'));

  // The owner advances the revision between the model's read/append and its next write.
  await pageChip().click();
  await expect(page).toHaveURL(/#\/space\/pages\//);
  // The page reloads when the owner comes back to it, so the gate waits for
  // the loaded body before it types. Without the wait the load can land
  // after the fill and wipe the owner's edit, which is a race in the gate,
  // not the owner's edit failing.
  await expect(editor).toHaveValue(appendedBody);
  await editor.fill(manualBody);
  await page.keyboard.press(saveShortcut);
  await expect(page.getByText('Saved', { exact: true })).toBeVisible();
  await expect.poll(async () => (await getPage()).revision).toBe(afterAppend.revision + 1);
  const afterManualEdit = await getPage();
  expect(afterManualEdit.body_md).toBe(manualBody);
  expect(afterManualEdit.revision).toBe(afterAppend.revision + 1);
  await page.screenshot({ path: resolve(evidence, 'space-m002-flow-owner-edit-before-conflict-' + run + '.png'), fullPage: true });
  await page.getByRole('link', { name: 'Open page chat', exact: true }).click();
  await expect(page).toHaveURL(new RegExp('#\\/chat\\/' + chatId + '$'));

  const staleTurn = await sendFlowTurn('stale-write', afterAppend.revision);
  const conflictEvent = staleTurn.events.filter({ hasText: /conflict/i }).last();
  await openWorkPanel(staleTurn.workPanel);
  await expect(conflictEvent).toBeVisible();
  // The content of the event, not its rendered text. The chat's work panel
  // closes itself when the conversation reloads after a run, and the rendered
  // text of a closed panel is empty while the content is still there.
  const conflictText = (await conflictEvent.textContent()) ?? '';
  expect(conflictText.toLowerCase()).toContain('conflict');
  // The event names the revision the page is at. The body hash and the
  // instruction belong to the tool result, which the server test covers.
  expect(conflictText).toContain(String(afterManualEdit.revision));
  expect(conflictText).not.toContain(manualBody);
  expect(conflictText).not.toContain(ownerOnlyLine);
  await page.screenshot({ path: resolve(evidence, 'space-m002-flow-stale-conflict-event-' + run + '.png'), fullPage: true });

  const advertisedResponse = await request.get(mockRoot + '/__test/advertised-tools');
  expect(advertisedResponse.status()).toBe(200);
  expect(await advertisedResponse.json()).toEqual(expect.arrayContaining(['tool_search', 'page']));
  const finalPage = await getPage();
  expect(finalPage.revision).toBe(afterManualEdit.revision);
  expect(finalPage.body_md).toBe(manualBody);
});

