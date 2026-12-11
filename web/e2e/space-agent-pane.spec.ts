import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type APIRequestContext, type Locator, type Page } from '@playwright/test';
import { mockProviderUrl } from './test-config';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const mockRoot = mockProviderUrl.replace(/\/v1$/, '');
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/space/007/screenshots');

const initialBody = '# M007 agent page\n\nThe owner writes here.\n\n## Agent notes\n\nThe section the agent may replace.\n';
const appendix = 'Appended by the M007 page agent fixture.';

async function createConnection(request: APIRequestContext, name: string) {
  const created = await request.post('/api/v1/connections', {
    headers,
    data: { name, base_url: mockProviderUrl }
  });
  expect(created.status(), await created.text()).toBe(201);
  return await created.json() as { id: string; name: string };
}

async function chooseModel(page: Page, connectionName: string, modelId: string) {
  await page.locator('.page-composer .model-picker-trigger').click();
  const picker = page.locator('.model-picker-content');
  await expect(picker).toBeVisible();
  const connection = picker.locator('.model-picker-connections').getByRole('button', { name: connectionName, exact: true });
  if (await connection.count()) await connection.dispatchEvent('click');
  const option = picker.locator('.model-option').filter({ hasText: modelId }).first();
  await expect(option).toBeVisible({ timeout: 15_000 });
  await option.dispatchEvent('click');
  await expect(picker).toHaveCount(0);
}

async function seedPage(request: APIRequestContext, title: string, body: string) {
  const response = await request.post('/api/v1/pages', { headers, data: { title, body_md: body } });
  expect([200, 201], await response.text()).toContain(response.status());
  const value = await response.json() as { id?: string; page?: { id: string } };
  const id = value.page?.id ?? value.id;
  expect(id).toBeTruthy();
  return id as string;
}

async function storedPage(request: APIRequestContext, id: string) {
  const response = await request.get('/api/v1/pages/' + encodeURIComponent(id), { headers: { Origin: origin } });
  expect(response.status(), await response.text()).toBe(200);
  return await response.json() as { id: string; body_md: string; revision: number };
}

async function waitForRun(request: APIRequestContext, runId: string) {
  await expect.poll(async () => {
    const response = await request.get('/api/v1/runs/' + encodeURIComponent(runId), { headers: { Origin: origin } });
    if (!response.ok()) return 'missing';
    return ((await response.json()) as { status: string }).status;
  }, { timeout: 90_000, intervals: [250, 500, 1000] }).toBe('completed');
}

/** A page chat that writes the page, started the way another tab would. */
async function startBackgroundAgentRun(
  request: APIRequestContext,
  pageId: string,
  connectionId: string,
  modelId: string,
  action: 'write' | 'replace'
) {
  const chatResponse = await request.post('/api/v1/pages/' + encodeURIComponent(pageId) + '/chats', { headers, data: {} });
  expect(chatResponse.status(), await chatResponse.text()).toBe(201);
  const chat = await chatResponse.json() as { id?: string; chat?: { id: string }; conversation?: { id: string } };
  const chatId = chat.chat?.id ?? chat.conversation?.id ?? chat.id;
  expect(chatId).toBeTruthy();
  const runResponse = await request.post('/api/v1/conversations/' + encodeURIComponent(chatId) + '/runs', {
    headers,
    data: {
      user_content: 'M007 page agent action: ' + action,
      model_connection_id: connectionId,
      model_id: modelId
    }
  });
  expect(runResponse.status(), await runResponse.text()).toBe(202);
  const run = await runResponse.json() as { id: string };
  await waitForRun(request, run.id);
  return run.id;
}

async function openPage(page: Page, id: string, width: number, height: number) {
  await page.setViewportSize({ width, height });
  await page.goto('/');
  await page.evaluate(() => localStorage.setItem('eggui.theme', 'light'));
  await page.goto('/#/space/pages/' + encodeURIComponent(id));
  await expect(page.getByRole('region', { name: 'Space' })).toBeVisible();
  await expect(page.getByRole('textbox', { name: 'Page title' })).toHaveValue(/M007/);
}

/** Where the caret is in a block, and the text in front of it. */
async function caretIn(block: Locator): Promise<{ inside: boolean; text: string } | null> {
  return block.evaluate(element => {
    const selection = window.getSelection();
    if (!selection || selection.rangeCount === 0) return null;
    const range = selection.getRangeAt(0);
    // The text in front of the caret is the range from the start of the
    // block to the caret, not the selection, which is collapsed.
    const before = document.createRange();
    before.selectNodeContents(element);
    before.setEnd(range.startContainer, range.startOffset);
    return {
      inside: element.contains(range.startContainer),
      text: before.cloneContents().textContent ?? ''
    };
  });
}

function toolbarAgent(page: Page) {
  return page.locator('.space-toolbar').getByRole('button', { name: /^(Agent|Hide agent)$/ });
}

function phoneAgent(page: Page) {
  // Space M013: the toolbar carries the Agent control at every width, so the
  // phone no longer repeats it in the Pages bar.
  return toolbarAgent(page);
}

async function clickSend(page: Page) {
  const started = page.waitForResponse(response =>
    response.request().method() === 'POST' && /\/api\/v1\/conversations\/[^/]+\/runs$/.test(response.url())
  );
  await page.locator('.page-composer').getByRole('button', { name: 'Send' }).click();
  const response = await started;
  expect(response.status()).toBe(202);
  return await response.json() as { id: string };
}

async function sendFromPane(page: Page, text: string) {
  await page.locator('#page-composer-input').fill(text);
  return clickSend(page);
}

test('Space M007 keeps the page on screen, shows the receipt, and undoes the agent write', async ({ page, request }) => {
  test.setTimeout(180_000);
  await mkdir(evidence, { recursive: true });
  const run = Date.now().toString(36) + '-' + Math.random().toString(16).slice(2, 8);
  const connectionName = 'M007 agent ' + run;

  await request.post(mockRoot + '/__test/reset');
  const connection = await createConnection(request, connectionName);
  const pageId = await seedPage(request, 'M007 agent page ' + run, initialBody);

  // An ordinary chat the owner had open before the pane took the selection.
  const chatResponse = await request.post('/api/v1/conversations', { headers, data: {} });
  expect(chatResponse.status()).toBe(201);
  const chat = await chatResponse.json() as { id: string };

  await openPage(page, pageId, 1440, 900);
  await page.goto('/#/chat/' + encodeURIComponent(chat.id));
  await expect(page.locator('#message-draft')).toBeVisible();
  // The chat route is handled when the app is ready, so wait for the
  // conversation to be selected before the page takes the route back.
  await expect(page.locator('[data-conversation-id="' + chat.id + '"]')).toHaveAttribute('aria-current', 'page');
  await page.goto('/#/space/pages/' + encodeURIComponent(pageId));
  await expect(page.getByRole('textbox', { name: 'Page title' })).toHaveValue(/M007/);

  await toolbarAgent(page).click();
  await expect(page.locator('.page-agent-pane')).toBeVisible();
  await chooseModel(page, connectionName, 'page-agent-model');

  const agentRun = await sendFromPane(page, 'M007 page agent action: write');
  await waitForRun(request, agentRun.id);

  const receipt = page.getByRole('region', { name: 'What the agent did' });
  await expect(receipt).toBeVisible({ timeout: 30_000 });
  await expect(receipt).toContainText('wrote revision 2, from revision 1');
  await expect(receipt).toContainText(appendix);
  // The route never left the page.
  expect(page.url()).toContain('#/space/pages/' + encodeURIComponent(pageId));

  // A clean page picks the write up within one poll interval.
  await expect(page.getByRole('textbox', { name: 'Markdown editor' })).toHaveValue(new RegExp(appendix));
  await expect(page.locator('.space-head-notice')).toContainText('wrote revision 2');
  await page.screenshot({ path: resolve(evidence, 'space-m007-pane-receipt-1440.png'), fullPage: true });

  await receipt.getByRole('button', { name: 'Undo' }).click();
  // The undo is a server round trip, so it is given the same room as the
  // write it undoes.
  await expect(receipt).toContainText('The write was undone', { timeout: 30_000 });
  await expect.poll(async () => (await storedPage(request, pageId)).body_md).not.toContain(appendix);
  await expect.poll(async () => (await storedPage(request, pageId)).body_md).toContain('The owner writes here.');

  // Closing the pane gives the conversation that was selected before back.
  await page.locator('.page-agent-pane').getByRole('button', { name: 'Close the agent pane' }).click();
  await expect(page.locator('.page-agent-pane')).toHaveCount(0);
  await expect(page.locator('[data-conversation-id="' + chat.id + '"]')).toHaveAttribute('aria-current', 'page');
});

test('Space M007 merges an append-only agent write into a dirty draft', async ({ page, request }) => {
  test.setTimeout(180_000);
  await mkdir(evidence, { recursive: true });
  const run = Date.now().toString(36) + '-' + Math.random().toString(16).slice(2, 8);
  const connectionName = 'M007 merge ' + run;

  await request.post(mockRoot + '/__test/reset');
  const connection = await createConnection(request, connectionName);
  const mergePage = await seedPage(request, 'M007 merge page ' + run, initialBody);

  await openPage(page, mergePage, 1440, 900);
  // Space M014: the owner writes in the document, so the draft is written
  // there and the place the owner leaves is the caret in the document.
  const paragraph = page.getByRole('textbox', { name: 'The owner writes here.' });
  await paragraph.click();
  await page.keyboard.press('End');
  await page.keyboard.type(' Owner draft line.');
  const before = await caretIn(paragraph);
  expect(before?.inside, 'the owner is writing in the line').toBe(true);
  expect(before?.text, 'the owner is writing at the end of the line').toContain('Owner draft line.');

  await startBackgroundAgentRun(request, mergePage, connection.id, 'page-agent-model', 'write');

  await expect(page.locator('.space-head-notice')).toContainText('appended to your draft', { timeout: 30_000 });
  await expect(paragraph).toContainText('Owner draft line.');
  await expect(page.locator('.space-document')).toContainText(appendix);
  // The caret stays where the owner left it.
  const after = await caretIn(paragraph);
  expect(after?.inside, 'the caret is still in the owner\'s line').toBe(true);
  expect(after?.text, 'the caret did not move').toContain('Owner draft line.');
  await page.screenshot({ path: resolve(evidence, 'space-m007-merged-draft-1440.png'), fullPage: true });
});

test('Space M007 keeps the dirty draft and the conflict notice when the write is not an append', async ({ page, request }) => {
  test.setTimeout(180_000);
  await mkdir(evidence, { recursive: true });
  const run = Date.now().toString(36) + '-' + Math.random().toString(16).slice(2, 8);
  const connectionName = 'M007 conflict ' + run;

  await request.post(mockRoot + '/__test/reset');
  const connection = await createConnection(request, connectionName);
  const conflictPage = await seedPage(request, 'M007 conflict page ' + run, initialBody);

  await openPage(page, conflictPage, 1440, 900);
  const conflictEditor = page.getByRole('textbox', { name: 'Markdown editor' });
  await conflictEditor.fill(initialBody + 'Owner draft line.\n');

  await startBackgroundAgentRun(request, conflictPage, connection.id, 'page-agent-model', 'replace');

  await expect(page.locator('.space-conflict')).toBeVisible({ timeout: 30_000 });
  await expect(page.locator('.space-conflict')).toContainText('Your draft remains unchanged');
  await expect(conflictEditor).toHaveValue(/Owner draft line\./);
  await expect(conflictEditor).not.toHaveValue(new RegExp(appendix));
  await page.screenshot({ path: resolve(evidence, 'space-m007-conflict-1440.png'), fullPage: true });
});

test('Space M007 asks for a change on a section and lands the proposal in the inbox', async ({ page, request }) => {
  test.setTimeout(180_000);
  await mkdir(evidence, { recursive: true });
  const run = Date.now().toString(36) + '-' + Math.random().toString(16).slice(2, 8);
  const connectionName = 'M007 proposal ' + run;

  await request.post(mockRoot + '/__test/reset');
  await createConnection(request, connectionName);
  const pageId = await seedPage(request, 'M007 proposal page ' + run, initialBody);

  await openPage(page, pageId, 1440, 900);
  await toolbarAgent(page).click();
  await expect(page.locator('.page-agent-pane')).toBeVisible();
  await chooseModel(page, connectionName, 'page-agent-model');

  // The section handle asks the agent for a change and names the section.
  await page.getByRole('button', { name: 'Actions for section Agent notes' }).click();
  await page.getByRole('menuitem', { name: 'Ask for change' }).click();
  const composer = page.locator('#page-composer-input');
  await expect(composer).toHaveValue(/section "Agent notes"/);
  await expect(composer).toBeFocused();
  // The route never left the page.
  expect(page.url()).toContain('#/space/pages/' + encodeURIComponent(pageId));

  const agentRun = await clickSend(page);
  await waitForRun(request, agentRun.id);

  // The model answered without writing to the page.
  const receipt = page.getByRole('region', { name: 'What the agent did' });
  await expect(receipt).toContainText('The agent answered without changing the page', { timeout: 30_000 });
  await expect.poll(async () => (await storedPage(request, pageId)).revision).toBe(1);

  // The proposal is in the inbox and applies through the existing flow.
  // Space M015: the inbox lives in the details drawer, so the drawer is
  // what the owner opens to reach it.
  await page.getByRole('button', { name: 'Details', exact: true }).click();
  await expect(page.locator('.space-details')).toBeVisible();
  const inbox = page.getByRole('region', { name: 'Proposals' });
  await inbox.getByRole('button', { name: 'Refresh' }).click();
  await expect(inbox).toContainText('Based on revision 1');
  await expect(inbox.getByRole('button', { name: 'Apply' })).toBeEnabled();
  await page.screenshot({ path: resolve(evidence, 'space-m007-proposal-inbox-1440.png'), fullPage: true });

  await inbox.getByRole('button', { name: 'Apply' }).click();
  await expect.poll(async () => (await storedPage(request, pageId)).revision).toBe(2);
  await expect.poll(async () => (await storedPage(request, pageId)).body_md).toContain(appendix);
  await expect(page.getByRole('textbox', { name: 'Markdown editor' })).toHaveValue(new RegExp(appendix), { timeout: 30_000 });
});

test('Space M007 opens the pane as a phone sheet and gives the focus back', async ({ page, request }) => {
  test.setTimeout(120_000);
  await mkdir(evidence, { recursive: true });
  const run = Date.now().toString(36) + '-' + Math.random().toString(16).slice(2, 8);
  await request.post(mockRoot + '/__test/reset');
  await createConnection(request, 'M007 phone ' + run);
  const pageId = await seedPage(request, 'M007 phone page ' + run, initialBody);

  await openPage(page, pageId, 390, 844);
  const trigger = phoneAgent(page);
  await expect(trigger).toBeVisible();
  await trigger.click();

  const pane = page.locator('.page-agent-pane');
  await expect(pane).toBeVisible();
  const box = await pane.boundingBox();
  expect(box, 'the phone sheet covers the viewport').not.toBeNull();
  expect(box!.x).toBeLessThanOrEqual(1);
  expect(box!.y).toBeLessThanOrEqual(1);
  expect(box!.width).toBeGreaterThanOrEqual(380);
  // The sheet must reach a usable composer, not only the opening state.
  await expect(pane.getByLabel('Message the agent about this page')).toBeVisible({ timeout: 30_000 });
  await page.screenshot({ path: resolve(evidence, 'space-m007-phone-sheet-390.png'), fullPage: true });

  await pane.getByRole('button', { name: 'Close the agent pane' }).click();
  await expect(pane).toHaveCount(0);
  await expect(trigger).toBeFocused();
});

test('Space M007 passes the accessibility scan at three widths', async ({ page, request }) => {
  test.setTimeout(180_000);
  await mkdir(evidence, { recursive: true });
  const run = Date.now().toString(36) + '-' + Math.random().toString(16).slice(2, 8);
  await request.post(mockRoot + '/__test/reset');
  await createConnection(request, 'M007 a11y ' + run);
  const pageId = await seedPage(request, 'M007 a11y page ' + run, initialBody);

  for (const [width, height] of [[1440, 900], [900, 1024], [390, 844]] as [number, number][]) {
    await openPage(page, pageId, width, height);
    if (width <= 640) await phoneAgent(page).click();
    else await toolbarAgent(page).click();
    await expect(page.locator('.page-agent-pane')).toBeVisible();

    const accessibility = await new AxeBuilder({ page }).include('.space-page').analyze();
    const violations = accessibility.violations.flatMap(violation => violation.nodes.map(node => ({ id: violation.id, target: node.target, failure: node.failureSummary })));
    expect(violations, 'no accessibility violation at ' + width + 'px: ' + JSON.stringify(violations)).toEqual([]);

    if (width === 1440) await page.screenshot({ path: resolve(evidence, 'space-m007-accessibility-1440.png'), fullPage: true });
    if (width === 390) await page.screenshot({ path: resolve(evidence, 'space-m007-accessibility-390.png'), fullPage: true });
  }
});