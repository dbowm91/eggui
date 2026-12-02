import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { mockProviderUrl } from './test-config';
import { gotoSettings } from './settings-nav';

// Bots M001–M004 browser gates: create and onboard a bot, rename it from chat,
// pause/resume, retire/re-enlist/delete, spend the token budget and recover it
// with a temporary increase, wake the bot, and dream a continuity note.

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const mockBaseUrl = mockProviderUrl;
const evidence = resolve(process.cwd(), '../plans/closure/bots/screenshots');

test.describe.configure({ timeout: 180_000 });

type BotPayload = {
  id: string;
  name: string;
  conversation_id: string;
  folder_id: string;
  state: string;
  onboarding: string;
  remaining_today: number;
  budget_paused: boolean;
  next_wake_at_ms: number | null;
  unmetered_today?: number;
  memory_work_tokens_today?: number;
  memory_work_calls_today?: number;
  model_connection_id?: string | null;
  model_id?: string | null;
};

test.beforeEach(async ({ request }) => {
  // Durable background work must not leak between runs.
  const bots = await (await request.get('/api/v1/bots')).json() as BotPayload[];
  for (const bot of bots) {
    await request.delete(`/api/v1/bots/${bot.id}`, { headers: { Origin: origin } });
  }
  const notifications = await (await request.get('/api/v1/notifications?limit=200&offset=0')).json() as Array<{ id: string }>;
  for (const notification of notifications) {
    await request.delete(`/api/v1/notifications/${notification.id}`, { headers: { Origin: origin } });
  }
  const conversations = await (await request.get('/api/v1/conversations?include_archived=true&limit=200&offset=0')).json() as Array<{ id: string }>;
  for (const conversation of conversations) {
    await request.delete(`/api/v1/conversations/${conversation.id}`, { headers: { Origin: origin } });
  }
});

async function createConnection(request: APIRequestContext) {
  const created = await request.post('/api/v1/connections', {
    headers,
    data: { name: `Bot mock ${Date.now()}-${Math.random().toString(16).slice(2, 8)}`, base_url: mockBaseUrl }
  });
  expect(created.status()).toBe(201);
  return await created.json() as { id: string; name: string };
}

async function createBot(request: APIRequestContext, name: string): Promise<BotPayload> {
  const created = await request.post('/api/v1/bots', { headers, data: { name } });
  expect(created.status()).toBe(201);
  return await created.json() as BotPayload;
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

async function send(page: Page, text: string) {
  await page.locator('#message-draft').fill(text);
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
}

function botRow(page: Page, botId: string) {
  return page.locator(`.sidebar-nav .bot-row[data-bot-id="${botId}"]`);
}

async function openBotMenu(page: Page, botName: string) {
  await page.getByRole('button', { name: `Bot actions for ${botName}` }).click();
  const menu = page.locator('.bot-menu-content');
  await expect(menu).toBeVisible();
  return menu;
}

async function bindModel(page: Page, connectionName: string, conversationId: string) {
  await page.goto(`/#/chat/${conversationId}`);
  await chooseModel(page, connectionName, 'bot-model');
  await send(page, 'Hello, this is the first message.');
  await expect(page.locator('.message.message--assistant').last()).toContainText('Noted.', { timeout: 30_000 });
}

test('a bot is created, onboarded, renamed in chat, paused, retired, re-enlisted and deleted', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const connection = await createConnection(request);

  await gotoSettings(page, 'bots');
  await page.getByRole('button', { name: 'New bot', exact: true }).click();
  await expect(page).toHaveURL(/#\/chat\//, { timeout: 20_000 });
  const conversationId = page.url().split('#/chat/')[1] ?? '';
  expect(conversationId).not.toBe('');

  // The onboarding message asks for a name, a profile and task interests.
  const onboarding = page.locator('.message.message--assistant').filter({ hasText: "I'm your new bot" });
  await expect(onboarding).toBeVisible({ timeout: 20_000 });
  await expect(onboarding).toContainText('What you would like to call me');
  await expect(onboarding).toContainText('A short profile of you');
  await expect(onboarding).toContainText('The kinds of tasks you would like help with');

  // A first-class sidebar row under the archive control, with a divider and no
  // collapsible header.
  const provisional = page.locator('.sidebar-nav .bot-row').first();
  await expect(provisional).toBeVisible();
  await expect(page.locator('.sidebar-bots-divider')).toBeVisible();
  await page.screenshot({ path: resolve(evidence, '01-bot-created-sidebar.png'), fullPage: false });

  // The rename happens in chat through set_bot_name; the row follows.
  await chooseModel(page, connection.name, 'bot-model');
  await send(page, 'Please call yourself Ada and remember that I work on compilers.');
  await expect(page.locator('.sidebar-nav .bot-row').filter({ hasText: 'Ada' })).toBeVisible({ timeout: 30_000 });
  await page.screenshot({ path: resolve(evidence, '02-bot-renamed-in-chat.png'), fullPage: false });

  // The rename is durable and the onboarding flag is complete.
  const bots = await (await request.get('/api/v1/bots')).json() as BotPayload[];
  expect(bots).toHaveLength(1);
  expect(bots[0].name).toBe('Ada');
  expect(bots[0].onboarding).toBe('complete');

  // Pause and resume from the row menu.
  let menu = await openBotMenu(page, 'Ada');
  await menu.getByRole('menuitem', { name: 'Pause' }).click();
  await expect(botRow(page, bots[0].id)).toHaveClass(/is-paused/, { timeout: 20_000 });
  menu = await openBotMenu(page, 'Ada');
  await menu.getByRole('menuitem', { name: 'Start' }).click();
  await expect(botRow(page, bots[0].id)).not.toHaveClass(/is-paused/, { timeout: 20_000 });

  // Retire: the row leaves the sidebar and the bot appears in Settings.
  menu = await openBotMenu(page, 'Ada');
  await menu.getByRole('menuitem', { name: 'Retire' }).click();
  const retireDialog = page.getByRole('alertdialog');
  await expect(retireDialog).toContainText('Retire Ada?');
  await retireDialog.getByRole('button', { name: 'Retire', exact: true }).click();
  await expect(botRow(page, bots[0].id)).toHaveCount(0, { timeout: 20_000 });

  await gotoSettings(page, 'bots');
  await expect(page.locator('#bots-title')).toBeVisible();
  const retiredList = page.locator('.bots-settings');
  await expect(retiredList).toContainText('Ada');
  await expect(retiredList).toContainText('Retired');
  await retiredList.scrollIntoViewIfNeeded();
  await page.screenshot({ path: resolve(evidence, '03-bot-retired-in-settings.png'), fullPage: false });

  // Re-enlist restores the row.
  await page.getByRole('button', { name: 'Re-enlist Ada' }).click();
  await expect(botRow(page, bots[0].id)).toBeVisible({ timeout: 20_000 });

  // Delete permanently removes the conversation and the bot.
  await gotoSettings(page, 'bots');
  await page.getByRole('button', { name: 'Retire Ada' }).click();
  await page.getByRole('alertdialog').getByRole('button', { name: 'Retire', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Delete Ada permanently' })).toBeVisible({ timeout: 20_000 });
  await page.getByRole('button', { name: 'Delete Ada permanently' }).click();
  const deleteDialog = page.getByRole('alertdialog');
  await expect(deleteDialog).toContainText('Delete Ada permanently?');
  await expect(deleteDialog).toContainText('coding workspace files');
  await expect(deleteDialog).toContainText("memory");
  await page.screenshot({ path: resolve(evidence, '04-bot-delete-confirmation.png'), fullPage: false });
  await deleteDialog.getByRole('button', { name: 'Delete permanently', exact: true }).click();
  await expect(page.locator('.bot-row')).toHaveCount(0, { timeout: 20_000 });

  // The delete action is async; wait for it instead of sampling the list once.
  await expect
    .poll(async () => {
      const remaining = await (await request.get('/api/v1/bots')).json() as BotPayload[];
      return remaining.length;
    }, { timeout: 20_000 })
    .toBe(0);
});

test('a spent budget pauses the bot, disables Start and a temporary increase returns it to work', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const connection = await createConnection(request);
  const bot = await createBot(request, 'Budget bot');
  await bindModel(page, connection.name, bot.conversation_id);

  // Pause while there is still allowance so the later Start is the control.
  let menu = await openBotMenu(page, bot.name);
  await menu.getByRole('menuitem', { name: 'Pause' }).click();
  await expect(botRow(page, bot.id)).toHaveClass(/is-paused/, { timeout: 20_000 });

  // Drop the daily budget below what the first run already charged.
  const patched = await request.patch(`/api/v1/bots/${bot.id}`, {
    headers,
    data: { daily_token_budget: 1000 }
  });
  expect(patched.ok()).toBe(true);
  const spent = await patched.json() as BotPayload;
  expect(spent.daily_token_budget).toBe(1000);
  // The run's usage charge lands on its terminal event, which can trail the
  // streamed assistant text by a moment. Wait for the charge, not the stream.
  await expect
    .poll(async () => {
      const current = (await (await request.get(`/api/v1/bots/${bot.id}`)).json()) as BotPayload;
      return current.remaining_today;
    }, { timeout: 20_000 })
    .toBe(0);

  await page.reload();
  const row = botRow(page, bot.id);
  // Let the conversation finish loading so the menu is captured over a settled page.
  await expect(page.locator('.message.message--assistant').last()).toBeVisible({ timeout: 20_000 });
  await expect(row).toHaveClass(/is-out-of-budget/, { timeout: 20_000 });
  await expect(row).toHaveClass(/is-paused/);
  await expect(row.getByText('Out of budget')).toBeAttached();

  // Start is disabled and explained, and Wake now is refused for the same reason.
  menu = await openBotMenu(page, bot.name);
  await page.waitForTimeout(400);
  await page.screenshot({ path: resolve(evidence, '05-bot-out-of-budget-menu.png'), fullPage: true });
  await expect(menu.getByRole('menuitem', { name: 'Start' })).toBeDisabled();
  await expect(menu.locator('[data-bot-wake-note]')).toContainText('Out of budget for today');
  await expect(menu.getByRole('menuitem', { name: 'Wake now' })).toBeDisabled();

  // A temporary increase raises the allowance until the next local midnight.
  await menu.getByRole('menuitem', { name: 'Temp increase' }).click();
  const panel = menu.locator('[data-bot-menu-panel="temp"]');
  await expect(panel).toBeVisible();
  await panel.locator(`input[aria-label="Temporary increase for ${bot.name}"]`).fill('1000000');
  await panel.getByRole('button', { name: `Apply temporary increase for ${bot.name}` }).click();
  await expect(row).not.toHaveClass(/is-out-of-budget/, { timeout: 20_000 });

  const increased = await (await request.get(`/api/v1/bots/${bot.id}`)).json() as BotPayload & { temp_budget_until_ms: number | null };
  expect(increased.remaining_today).toBeGreaterThan(0);
  expect(increased.temp_budget_until_ms).not.toBeNull();

  // Start works again and the bot leaves the paused state. The menu stays open
  // after the inline editor closes, so dismiss it before reopening.
  await page.keyboard.press('Escape');
  await expect(page.locator('.bot-menu-content')).toHaveCount(0);
  menu = await openBotMenu(page, bot.name);
  await expect(menu.getByRole('menuitem', { name: 'Start' })).toBeEnabled();
  await menu.getByRole('menuitem', { name: 'Start' }).click();
  await expect(row).not.toHaveClass(/is-paused/, { timeout: 20_000 });

  // Settings shows the same budget numbers and today's usage.
  await gotoSettings(page, 'bots');
  const settingsRow = page.locator(`.bot-settings-row[data-bot-id="${bot.id}"]`);
  await expect(settingsRow).toBeVisible();
  await expect(settingsRow).toContainText('Active');
  await settingsRow.scrollIntoViewIfNeeded();
  await page.screenshot({ path: resolve(evidence, '06-bot-budget-settings.png'), fullPage: false });
});

test('a bot wakes on demand, shows the working indicator, records the wake and schedules the next one', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const connection = await createConnection(request);
  const bot = await createBot(request, 'Wake bot');
  await bindModel(page, connection.name, bot.conversation_id);

  const row = botRow(page, bot.id);
  await expect(row).toBeVisible({ timeout: 20_000 });
  const menu = await openBotMenu(page, bot.name);
  await expect(menu).toContainText('No wake scheduled');
  await expect(menu).toContainText('Wakes today 0 / 288');
  await menu.getByRole('menuitem', { name: 'Wake now' }).click();

  // The scheduler tick claims the wake; the row shows it is working.
  await expect(row.locator('[data-bot-working]')).toBeVisible({ timeout: 45_000 });
  await page.screenshot({ path: resolve(evidence, '07-bot-working-indicator.png'), fullPage: false });
  await expect(row.locator('[data-bot-working]')).toHaveCount(0, { timeout: 90_000 });

  // The wake run scheduled the next wake and the history records the outcome.
  await gotoSettings(page, 'bots');
  const wakePanel = page.locator(`[data-bot-wake-panel="${bot.id}"]`);
  await expect(wakePanel).toBeVisible();
  // The manual wake ran and its successor (a queued timer wake) was created, so
  // the day's count is two and the history is newest first.
  await expect(wakePanel).toContainText(/Wakes today [12] \/ 288/, { timeout: 30_000 });
  const history = wakePanel.locator('.bot-wake-list li');
  await expect(history.filter({ hasText: 'Manual' }).first()).toContainText('Completed', { timeout: 60_000 });
  await expect(history.filter({ hasText: 'Timer' }).first()).toContainText('Queued');
  await wakePanel.scrollIntoViewIfNeeded();
  await page.screenshot({ path: resolve(evidence, '08-bot-wake-history.png'), fullPage: false });

  const record = await (await request.get(`/api/v1/bots/${bot.id}`)).json() as BotPayload;
  expect(record.next_wake_at_ms).not.toBeNull();
});

test('a dream writes a bounded continuity note that Settings shows', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const connection = await createConnection(request);
  const bot = await createBot(request, 'Dream bot');
  await bindModel(page, connection.name, bot.conversation_id);

  await gotoSettings(page, 'bots');
  const memory = page.locator(`[data-bot-memory="${bot.id}"]`);
  await expect(memory).toBeVisible();
  await memory.getByRole('button', { name: `Show memory for ${bot.name}` }).click();
  await expect(memory).toContainText('No continuity note yet. A dream writes one.');
  await expect(memory).toContainText('No summary yet');

  await memory.getByRole('button', { name: `Dream now for ${bot.name}` }).click();

  // The dream wake runs through the scheduler and writes the continuity note.
  await expect(memory).toContainText('The owner works on compilers', { timeout: 90_000 });
  await expect(memory).toContainText('v1');
  await expect(memory).not.toContainText('No continuity note yet');
  await page.screenshot({ path: resolve(evidence, '09-bot-continuity-note.png'), fullPage: false });

  // The note is installed while the dream runs, but the dream schedule is
  // stamped when the wake settles, so the stamp can arrive a moment later.
  await expect
    .poll(
      async () => {
        const current = await (
          await request.get(`/api/v1/bots/${bot.id}/continuity`)
        ).json() as { last_dream_at_ms: number | null };
        return current.last_dream_at_ms;
      },
      { timeout: 30_000, intervals: [1_000] }
    )
    .not.toBeNull();

  const continuity = await (await request.get(`/api/v1/bots/${bot.id}/continuity`)).json() as {
    continuity: string | null;
    continuity_version: number;
    last_dream_at_ms: number | null;
  };
  expect(continuity.continuity).toContain('compilers');
  expect(continuity.continuity_version).toBe(1);
  expect(continuity.last_dream_at_ms).not.toBeNull();
});

test('a provider that reports no usage is recorded as an unmetered call', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const connection = await createConnection(request);
  const bot = await createBot(request, 'Unmetered bot');

  await page.goto(`/#/chat/${bot.conversation_id}`);
  await chooseModel(page, connection.name, 'bot-unmetered-model');
  await send(page, 'Hello, this is the first message.');
  await expect(page.locator('.message.message--assistant').last()).toContainText('Noted.', { timeout: 30_000 });

  // The call reported no usage. It is recorded as unmetered, never dropped.
  await expect
    .poll(async () => {
      const record = await (await request.get(`/api/v1/bots/${bot.id}`)).json() as BotPayload;
      return record.unmetered_today ?? 0;
    }, { timeout: 30_000 })
    .toBeGreaterThan(0);
  const record = await (await request.get(`/api/v1/bots/${bot.id}`)).json() as BotPayload;
  const calls = record.unmetered_today ?? 0;

  await gotoSettings(page, 'bots');
  const settingsRow = page.locator(`.bot-settings-row[data-bot-id="${bot.id}"]`);
  await expect(settingsRow).toBeVisible();
  const unmetered = settingsRow.locator('.bot-budget-unmetered');
  await expect(unmetered).toContainText(
    `${calls.toLocaleString()} ${calls === 1 ? 'call' : 'calls'} reported no usage today`
  );
  await expect(unmetered).toContainText('recorded but cannot be charged');
  await settingsRow.scrollIntoViewIfNeeded();
  await page.screenshot({ path: resolve(evidence, '10-bot-unmetered-calls.png'), fullPage: false });
});

test('the bot chat shows the context it is given and offers no reset', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const connection = await createConnection(request);
  const bot = await createBot(request, 'Context bot');
  await bindModel(page, connection.name, bot.conversation_id);

  // The inspector exists only for a bot's one conversation.
  const toggle = page.getByRole('button', { name: 'Bot context', exact: true });
  await expect(toggle).toBeVisible();
  await toggle.click();
  const panel = page.getByRole('tabpanel', { name: 'Bot context' });
  await expect(panel).toBeVisible();
  await expect(panel).toContainText('Context the bot is given');
  await expect(panel).toContainText('not a message');
  await expect(panel.getByText('Summary version')).toBeVisible();
  await expect(panel.getByText('Continuity version')).toBeVisible();
  await expect(panel.getByText('Tail messages')).toBeVisible();
  // Memory M015: the bot's own memory is its own section and the owner
  // channel is a separate one, so the panel names the bot's section.
  for (const section of ['summary', 'continuity', 'bot_memory', 'tail']) {
    const item = panel.locator(`[data-context-section="${section}"]`);
    await expect(item).toBeVisible();
    await expect(item.locator('.hint')).not.toBeEmpty();
  }
  // Memory M024: every rendered section carries its own heading. A section the
  // contract does not cover would render an empty heading here.
  const emptyHeadings = await panel
    .locator('[data-context-section] h3')
    .evaluateAll(nodes =>
      nodes.map(node => (node.textContent ?? '').trim()).filter(text => text === '')
    );
  expect(emptyHeadings).toEqual([]);
  await expect(panel.locator('[data-context-section="tail"]')).toContainText(/message/i);
  await page.screenshot({ path: resolve(evidence, '11-bot-context-panel.png'), fullPage: false });

  // An ordinary chat has no Context toggle and no bot panel.
  const created = await request.post('/api/v1/conversations', { headers, data: {} });
  expect(created.status()).toBe(201);
  const chat = await created.json() as { id: string };
  await page.goto(`/#/chat/${chat.id}`);
  await expect(page.locator('#message-draft')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Bot context', exact: true })).toHaveCount(0);
});

test('a running wake shows its lease duration in the wake panel', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const connection = await createConnection(request);
  const bot = await createBot(request, 'Lease bot');
  await page.goto(`/#/chat/${bot.conversation_id}`);
  await chooseModel(page, connection.name, 'bot-slow-wake-model');
  await send(page, 'Hello, this is the first message.');
  await expect(page.locator('.message.message--assistant').last()).toContainText('Noted.', { timeout: 30_000 });

  const row = botRow(page, bot.id);
  const menu = await openBotMenu(page, bot.name);
  await menu.getByRole('menuitem', { name: 'Wake now' }).click();
  await expect(row.locator('[data-bot-working]')).toBeVisible({ timeout: 45_000 });

  await gotoSettings(page, 'bots');
  const wakePanel = page.locator(`[data-bot-wake-panel="${bot.id}"]`);
  await expect(wakePanel).toBeVisible();
  const running = wakePanel.locator('.bot-wake-running');
  await expect(running).toContainText(/running for (less than a minute|\d+ minutes?)/, { timeout: 30_000 });
  await wakePanel.scrollIntoViewIfNeeded();
  await page.screenshot({ path: resolve(evidence, '12-bot-wake-lease.png'), fullPage: false });

  // The wake settles exactly once and the duration disappears.
  await expect(wakePanel.locator('[data-wake-state="completed"]').first()).toBeVisible({ timeout: 90_000 });
  await expect(running).toHaveCount(0);
});

test('the model a wake will use is visible and changeable in Settings and Details', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const connection = await createConnection(request);
  const bot = await createBot(request, 'Model bot');
  await bindModel(page, connection.name, bot.conversation_id);

  // The generic conversation delete refuses a bot conversation.
  const refused = await request.delete(`/api/v1/conversations/${bot.conversation_id}`, { headers: { Origin: origin } });
  expect(refused.status()).toBe(409);
  expect(await refused.json()).toMatchObject({ code: 'bot_conversation_locked' });

  // Settings shows the binding the first owner run wrote.
  await gotoSettings(page, 'bots');
  const row = page.locator(`.bot-settings-row[data-bot-id="${bot.id}"]`);
  const model = row.locator(`[data-bot-model="${bot.id}"]`);
  await expect(model).toContainText('bot-model');
  await expect(model).not.toContainText('No model bound yet');

  // The owner changes it explicitly; the pair round-trips.
  await model.getByRole('button', { name: `Change model for ${bot.name}` }).click();
  const connectionSelect = model.locator(`select[aria-label="Connection for ${bot.name}"]`);
  await connectionSelect.selectOption(connection.id);
  const modelSelect = model.locator(`select[aria-label="Model for ${bot.name}"]`);
  await expect(modelSelect.locator('option', { hasText: 'bot-heavy-model' })).toHaveCount(1, { timeout: 15_000 });
  await modelSelect.selectOption('bot-heavy-model');
  await model.getByRole('button', { name: 'Save model' }).click();
  await expect(model).toContainText('bot-heavy-model', { timeout: 20_000 });
  await row.scrollIntoViewIfNeeded();
  await page.screenshot({ path: resolve(evidence, '13-bot-model-binding.png'), fullPage: false });

  const record = await (await request.get(`/api/v1/bots/${bot.id}`)).json() as BotPayload;
  expect(record.model_connection_id).toBe(connection.id);
  expect(record.model_id).toBe('bot-heavy-model');

  // Details shows the same binding read-only, never a credential.
  await page.goto(`/#/chat/${bot.conversation_id}`);
  await page.getByRole('button', { name: 'Details', exact: true }).click();
  const details = page.getByRole('tabpanel', { name: 'Details' });
  await expect(details).toContainText('Bot model');
  await expect(details).toContainText('bot-heavy-model');
});

test('a check runs deterministically and wakes the bot only on a match', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const connection = await createConnection(request);
  const bot = await createBot(request, 'Check bot');
  await bindModel(page, connection.name, bot.conversation_id);

  // A failing check: the fixture runner returns exit 1 and the condition matches.
  const created = await request.post(`/api/v1/bots/${bot.id}/checks`, {
    headers,
    data: { name: 'Feed', script: 'exit 1', interval_seconds: 300, condition: 'nonzero' }
  });
  expect(created.status()).toBe(201);
  const check = await created.json() as { id: string; name: string };
  expect(check.name).toBe('Feed');

  const ran = await request.post(`/api/v1/bots/${bot.id}/checks/${check.id}/run`, { headers });
  expect(ran.status()).toBe(202);

  // The run matches, stores the exit and enqueues exactly one wake.
  await expect
    .poll(async () => {
      const runs = await (await request.get(`/api/v1/bots/${bot.id}/checks/${check.id}/runs?limit=5`)).json() as Array<{ outcome: string; exit_code: number | null; wake_id: string | null }>;
      return runs[0]?.outcome ?? '';
    }, { timeout: 30_000 })
    .toBe('matched');
  const runs = await (await request.get(`/api/v1/bots/${bot.id}/checks/${check.id}/runs?limit=5`)).json() as Array<{ outcome: string; exit_code: number | null; wake_id: string | null }>;
  expect(runs[0].exit_code).toBe(1);
  expect(runs[0].wake_id).not.toBeNull();

  // The wake is a notification wake carrying the check reason.
  await expect
    .poll(async () => {
      const wakes = await (await request.get(`/api/v1/bots/${bot.id}/wakes?limit=5`)).json() as Array<{ trigger: string; reason: string }>;
      return wakes.some(wake => wake.trigger === 'notification' && wake.reason.includes('Check "Feed"'));
    }, { timeout: 45_000 })
    .toBe(true);

  // Settings shows the check, its last run, the excerpt and the script.
  await gotoSettings(page, 'bots');
  const panel = page.locator(`[data-bot-checks="${bot.id}"]`);
  await expect(panel).toBeVisible();
  await expect(panel).toContainText('Feed');
  await expect(panel).toContainText('Last run matched');
  await expect(panel).toContainText('exit 1');
  await expect(panel).toContainText('fixture: exit 1');
  await panel.getByText(/Script · checks\//).click();
  await expect(panel.locator('.bot-check-script-text')).toContainText('exit 1');
  await panel.scrollIntoViewIfNeeded();
  await page.screenshot({ path: resolve(evidence, '14-bot-check-panel.png'), fullPage: false });

  // A quiet check enqueues nothing.
  const quiet = await request.post(`/api/v1/bots/${bot.id}/checks`, {
    headers,
    data: { name: 'Quiet', script: 'echo stable', interval_seconds: 300, condition: 'nonzero' }
  });
  expect(quiet.status()).toBe(201);
  const quietCheck = await quiet.json() as { id: string };
  const quietRun = await request.post(`/api/v1/bots/${bot.id}/checks/${quietCheck.id}/run`, { headers });
  expect(quietRun.status()).toBe(202);
  await expect
    .poll(async () => {
      const quietRuns = await (await request.get(`/api/v1/bots/${bot.id}/checks/${quietCheck.id}/runs?limit=5`)).json() as Array<{ outcome: string; wake_id: string | null }>;
      return quietRuns[0]?.outcome ?? '';
    }, { timeout: 30_000 })
    .toBe('quiet');
  const quietRuns = await (await request.get(`/api/v1/bots/${bot.id}/checks/${quietCheck.id}/runs?limit=5`)).json() as Array<{ wake_id: string | null }>;
  expect(quietRuns[0].wake_id).toBeNull();
});

// Memory M009: the disclosure lists exactly the memory the bot's prompt carried,
// and the extraction call made on the bot's behalf is charged to its ledger.
test('a bot discloses the memory its prompt carried and charges its memory work', async ({ page, request }) => {
  test.setTimeout(240_000);
  await mkdir(evidence, { recursive: true });
  // Earlier specs may leave automatic capture off; this gate needs the ordinary
  // owner setting so the run enqueues an extraction job.
  const settings = await request.patch('/api/v1/settings', {
    headers,
    data: { memory_enabled: true, memory_auto_capture: true }
  });
  expect(settings.status()).toBe(200);
  const connection = await createConnection(request);
  const bot = await createBot(request, 'Disclosure bot');
  await page.goto(`/#/chat/${bot.conversation_id}`);
  await chooseModel(page, connection.name, 'bot-model');

  // One project memory in the bot's hidden folder. It is the only eligible item,
  // so the disclosure and the inspector must both name exactly it.
  const created = await request.post('/api/v1/memories', {
    headers,
    data: {
      scope: 'project',
      folder_id: bot.folder_id,
      kind: 'fact',
      title: 'DISCLOSURE-MEMORY',
      content: 'The release train leaves on Thursday.'
    }
  });
  expect(created.status()).toBe(201);

  await send(page, 'When does the release train leave?');
  const assistant = page.locator('.message.message--assistant').last();
  await expect(assistant).toContainText('Noted.', { timeout: 30_000 });
  const disclosure = assistant.locator('.memory-disclosure');
  await expect(disclosure).toBeVisible();
  // Memory M015: the disclosure separates the bot's own channel from the
  // owner channel, so the label names the channel rather than a bare count.
  await expect(disclosure).toContainText('Used 1 bot');
  await disclosure.locator('summary').click();
  await expect(disclosure.locator('.memory-disclosure-title')).toHaveText(['DISCLOSURE-MEMORY']);
  await expect(disclosure).not.toContainText('bot-wake-brief');

  // The inspector's memory section and item list describe the same block.
  await page.getByRole('button', { name: 'Bot context', exact: true }).click();
  const panel = page.getByRole('tabpanel', { name: 'Bot context' });
  await expect(panel).toBeVisible();
  await expect(panel.locator('[data-context-section="bot_memory"]')).toContainText('1 bot item');
  const items = panel.getByRole('group', { name: 'Memory items' });
  await expect(items.locator('.bot-context-memory-title')).toHaveCount(1);
  await expect(items).toContainText('DISCLOSURE-MEMORY');
  await page.screenshot({ path: resolve(evidence, '15-bot-memory-disclosure.png'), fullPage: false });

  // The extraction job debounces 90 seconds before its provider call, and that
  // call is charged to the bot's own ledger under `extraction`.
  await expect
    .poll(async () => {
      const record = await (await request.get(`/api/v1/bots/${bot.id}`)).json() as BotPayload;
      return record.memory_work_calls_today ?? 0;
    }, { timeout: 210_000, intervals: [2_000] })
    .toBeGreaterThan(0);

  await gotoSettings(page, 'bots');
  const settingsRow = page.locator(`.bot-settings-row[data-bot-id="${bot.id}"]`);
  await expect(settingsRow).toBeVisible();
  const memoryWork = settingsRow.locator('.bot-budget-memory');
  await expect(memoryWork).toContainText('Background memory work:');
  await expect(memoryWork).toContainText('Already included above.');
  // Frame the usage lines, not the row header, so the evidence shows the
  // memory-work share beside today's total.
  await settingsRow.locator('.bot-budget-usage').first().scrollIntoViewIfNeeded();
  await page.screenshot({ path: resolve(evidence, '16-bot-memory-work-budget.png'), fullPage: false });
});

// Bots M012: a continuity rewrite keeps the note it replaced, a collapse is
// refused by default, and the wake composition carries the outcomes section.
test('a continuity rewrite keeps the previous note and refuses a collapse', async ({ page, request }) => {
  test.setTimeout(240_000);
  await mkdir(evidence, { recursive: true });
  // The fixture provider walks a fixed dream-note sequence: two notes over the
  // 512-byte floor, then a collapse the guard must refuse.
  const mockOrigin = mockProviderUrl.replace(/\/v1\/?$/, '');
  expect((await request.post(`${mockOrigin}/__test/reset-dreams`)).status()).toBe(204);
  const connection = await createConnection(request);
  const bot = await createBot(request, 'Rewrite bot');
  await bindModel(page, connection.name, bot.conversation_id);

  await gotoSettings(page, 'bots');
  const memory = page.locator(`[data-bot-memory="${bot.id}"]`);
  await expect(memory).toBeVisible();
  await memory.getByRole('button', { name: `Show memory for ${bot.name}` }).click();
  const dream = memory.getByRole('button', { name: `Dream now for ${bot.name}` });

  // First cycle: version 1 and nothing to rotate yet.
  await dream.click();
  await expect(memory).toContainText('The owner works on compilers', { timeout: 90_000 });
  await expect(memory).toContainText('v1');
  await expect(memory.locator('.bot-memory-previous')).toHaveCount(0);

  // Second cycle: version 2 keeps the note it replaced.
  await dream.click();
  await expect(memory).toContainText('v2', { timeout: 90_000 });
  const previous = memory.locator('.bot-memory-previous');
  await expect(previous).toBeVisible();
  await expect(previous.locator('summary')).toContainText('Previous note');
  await expect(previous.locator('p.bot-memory-note-text')).toContainText(
    'The owner works on compilers'
  );

  // Third cycle collapses: refused, nothing written, the count visible.
  await dream.click();
  await expect
    .poll(
      async () => {
        const record = (await (
          await request.get(`/api/v1/bots/${bot.id}/continuity`)
        ).json()) as { continuity_refusals?: number };
        return record.continuity_refusals ?? 0;
      },
      { timeout: 90_000, intervals: [1_000] }
    )
    .toBeGreaterThan(0);
  const after = (await (await request.get(`/api/v1/bots/${bot.id}/continuity`)).json()) as {
    continuity_version: number;
    continuity: string | null;
    continuity_refusals: number;
    previous_continuity: string | null;
  };
  expect(after.continuity_version).toBe(2);
  expect(after.continuity).not.toBe('Done.');
  expect(after.previous_continuity).toContain('The owner works on compilers');
  await expect(memory.locator('.bot-memory-refusals')).toContainText(
    'refused by the shrink guard',
    { timeout: 30_000 }
  );
  await memory.scrollIntoViewIfNeeded();
  await page.screenshot({
    path: resolve(evidence, '17-bot-continuity-history.png'),
    fullPage: false
  });

  // The wake composition carries the outcomes section, in composition order.
  await page.goto(`/#/chat/${bot.conversation_id}`);
  await page.getByRole('button', { name: 'Bot context', exact: true }).click();
  const panel = page.getByRole('tabpanel', { name: 'Bot context' });
  await expect(panel).toBeVisible();
  await panel.locator('[data-context-profile="wake"]').click();
  const outcomes = panel.locator('[data-context-section="outcomes"]');
  await expect(outcomes).toBeVisible({ timeout: 30_000 });
  await expect(outcomes).toContainText('terminal wake');
  const order = await panel
    .locator('[data-context-section]')
    .evaluateAll(nodes => nodes.map(node => node.getAttribute('data-context-section')));
  // The team section is part of the wake context since A004: the root sees who
  // needs it. Memory M015/M016/M019 put the bot's own memory, its episode tail
  // and the harness log between the team section and the recent tail.
  expect(order).toEqual([
    'summary',
    'continuity',
    'outcomes',
    'team',
    'bot_memory',
    'episodes',
    'harness_development',
    'tail'
  ]);
  await page.screenshot({ path: resolve(evidence, '18-bot-wake-outcomes.png'), fullPage: false });
});

// Bots M013: a dream proposes, the owner applies, and memory only changes then.
test('a dream proposes a memory change that the owner applies or rejects', async ({ page, request }) => {
  test.setTimeout(240_000);
  await mkdir(evidence, { recursive: true });
  const mockOrigin = mockProviderUrl.replace(/\/v1\/?$/, '');
  expect((await request.post(`${mockOrigin}/__test/reset-dreams`)).status()).toBe(204);
  const connection = await createConnection(request);
  const bot = await createBot(request, 'Proposal bot');
  // Memory M021: a run has exactly one memory-write path. A bot that decides
  // for itself writes its own memory active through memory_remember, so the
  // owner-review path this gate covers is the non-autonomous one, where the
  // main agent proposes through memory_propose.
  const autonomy = await request.post(`/api/v1/bots/${bot.id}/autonomy`, {
    headers,
    data: { autonomous: false }
  });
  expect(autonomy.status()).toBe(200);
  await bindModel(page, connection.name, bot.conversation_id);

  // The memory the dream will propose replacing.
  const created = await request.post('/api/v1/memories', {
    headers,
    data: {
      scope: 'project',
      folder_id: bot.folder_id,
      kind: 'fact',
      title: 'Portal migration',
      content: 'The portal migration lands in April.'
    }
  });
  expect(created.status()).toBe(201);
  const target = (await created.json()) as { id: string };

  // The owner's sentence is the evidence the proposal quotes, and the marker
  // tells the fixture provider which memory to target.
  await send(
    page,
    `Please record that the portal migration now lands in March. [target=${target.id}]`
  );
  await expect(page.locator('.message.message--assistant').last()).toContainText('Noted.', {
    timeout: 30_000
  });

  await gotoSettings(page, 'bots');
  const memory = page.locator(`[data-bot-memory="${bot.id}"]`);
  await expect(memory).toBeVisible();
  await memory.getByRole('button', { name: `Show memory for ${bot.name}` }).click();
  const dream = memory.getByRole('button', { name: `Dream now for ${bot.name}` });

  // The dream writes a note and proposes the supersession.
  await dream.click();
  const proposals = memory.locator(`[data-bot-proposals="${bot.id}"]`);
  await expect(proposals).toBeVisible();
  const pending = proposals.locator('[data-proposal-id]').first();
  await expect(pending).toBeVisible({ timeout: 120_000 });
  await expect(pending).toContainText('Replace');
  await expect(pending).toContainText('Portal migration moved');
  await expect(pending).toContainText('Portal migration');
  await expect(pending.locator('[data-proposal-quote]')).toContainText(
    'Please record that the portal migration now lands in March.'
  );
  await expect(pending.locator('[data-proposal-protected]')).toBeVisible();

  // Nothing changed yet: the target is still active and there is one memory.
  const before = (await (await request.get('/api/v1/memories?scope=project')).json()) as Array<{
    id: string;
    status: string;
  }>;
  const stillActive = before.find(item => item.id === target.id);
  expect(stillActive?.status).toBe('active');
  await memory.scrollIntoViewIfNeeded();
  await page.screenshot({ path: resolve(evidence, '19-bot-memory-proposal.png'), fullPage: false });

  // Applying a protected target asks first, then supersedes.
  await pending.getByRole('button', { name: /^Apply memory proposal/ }).click();
  // The shared confirmation is an alert dialog.
  const dialog = page.getByRole('alertdialog');
  await expect(dialog).toBeVisible();
  await expect(dialog).toContainText('Replace a protected memory?');
  await dialog.getByRole('button', { name: 'Apply anyway' }).click();

  await expect
    .poll(
      async () => {
        const rows = (await (
          await request.get('/api/v1/memories?scope=project&status=superseded')
        ).json()) as Array<{ id: string; status: string }>;
        return rows.some(item => item.id === target.id);
      },
      { timeout: 30_000, intervals: [1_000] }
    )
    .toBe(true);
  const active = (await (await request.get('/api/v1/memories?scope=project')).json()) as Array<{
    id: string;
    title: string;
    status: string;
  }>;
  expect(active.some(item => item.title === 'Portal migration moved' && item.status === 'active')).toBe(
    true
  );

  // The applied filter shows the resolved proposal.
  await proposals.getByRole('button', { name: 'Applied' }).click();
  const applied = proposals.locator('[data-proposal-id]').first();
  await expect(applied).toContainText('applied', { timeout: 30_000 });
  await memory.scrollIntoViewIfNeeded();
  await page.screenshot({ path: resolve(evidence, '20-bot-proposal-applied.png'), fullPage: false });
});
