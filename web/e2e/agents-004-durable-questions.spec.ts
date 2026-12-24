import { execFileSync } from 'node:child_process';
import { mkdir, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { gotoSettings } from './settings-nav';

// The browser gate checks durable bot questions using the existing
// QuestionCard and sidebar marker. A seeded pending question is answered in
// the card, the answer queues a notification wake, the marker clears, and
// double-answer and expired errors stay accessible. No provider call is made.

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/agents/004/screenshots');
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

type BotWake = {
  id: string;
  trigger: string;
  state: string;
  reason: string;
  attempt: number;
  retry_of: string | null;
};

type QuestionSet = {
  id: string;
  run_id: string;
  conversation_id: string;
  questions: Array<{
    id: string;
    prompt: string;
    options: Array<{ id: string; label: string }>;
    allow_freeform: boolean;
    allow_skip: boolean;
  }>;
};

function sqlText(value: string): string {
  return `'${value.replaceAll("'", "''")}'`;
}

function seed(sql: string): void {
  execFileSync(sqlite, ['-cmd', '.timeout 8000', adminDatabase(), sql], { stdio: 'pipe' });
}

function seedQuestion(
  bot: BotPayload,
  prompt: string,
  optionLabels: string[],
  expiresAtMs: number
): string {
  const stamp = Date.now();
  const id = `a004-question-${stamp}-${Math.random().toString(16).slice(2, 8)}`;
  const questions = [{
    id: `question-${stamp}`,
    prompt,
    options: optionLabels.map((label, index) => ({ id: `option-${index}`, label })),
    allow_freeform: true,
    allow_skip: true
  }];
  const created = Math.min(Date.now(), expiresAtMs - 60_000);
  seed(
    `INSERT INTO bot_questions(id,bot_id,conversation_id,run_id,wake_id,questions_json,answers_json,status,created_at_ms,expires_at_ms) VALUES(` +
    `${sqlText(id)},${sqlText(bot.id)},${sqlText(bot.conversation_id)},NULL,NULL,` +
    `${sqlText(JSON.stringify(questions))},NULL,'pending',${created},${expiresAtMs});`
  );
  return id;
}

async function createBot(request: APIRequestContext, name: string): Promise<BotPayload> {
  const created = await request.post('/api/v1/bots', { headers, data: { name } });
  expect(created.status()).toBe(201);
  return await created.json() as BotPayload;
}

async function conversationQuestions(
  request: APIRequestContext,
  conversationId: string
): Promise<QuestionSet[]> {
  const response = await request.get(`/api/v1/conversations/${conversationId}/questions`);
  expect(response.status()).toBe(200);
  return (await response.json() as { questions: QuestionSet[] }).questions;
}

async function botWakes(request: APIRequestContext, botId: string): Promise<BotWake[]> {
  const response = await request.get(`/api/v1/bots/${botId}/wakes`);
  expect(response.status()).toBe(200);
  return await response.json() as BotWake[];
}

function botRow(page: Page, botId: string) {
  return page.locator(`.sidebar-nav .bot-row[data-bot-id="${botId}"]`);
}

test.describe.configure({ timeout: 180_000 });

test.beforeEach(async ({ request }) => {
  await mkdir(evidence, { recursive: true });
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

test('a durable bot question is answered in the card, queues a notification wake and clears the sidebar marker', async ({ page, request }) => {
  test.setTimeout(180_000);
  const bot = await createBot(request, `Durable question bot ${Date.now()}`);
  const questionId = seedQuestion(
    bot,
    'Which deployment window should I use?',
    ['Early window', 'Late window'],
    Date.now() + 5 * 60 * 1000
  );
  const seeded = await conversationQuestions(request, bot.conversation_id);
  expect(seeded.map(set => set.id)).toContain(questionId);

  await page.goto(`/#/chat/${bot.conversation_id}`);
  const card = page.locator('.question-card');
  await expect(card).toBeVisible({ timeout: 20_000 });
  await expect(card.locator('.question-prompt')).toHaveText(
    'Which deployment window should I use?'
  );
  const row = botRow(page, bot.id);
  const marker = row.locator('.bot-question');
  await expect(marker).toBeVisible({ timeout: 20_000 });
  await expect(marker).toHaveAttribute('aria-label', 'Waiting for your answer');
  await page.screenshot({ path: resolve(evidence, '004-question-card-pending.png') });

  // The marker is in the bot row's accessibility tree.
  const rowAria = await row.ariaSnapshot();
  expect(rowAria).toContain('Waiting for your answer');
  await writeFile(resolve(evidence, '004-question-sidebar-aria.yml'), rowAria, 'utf8');

  // The card exposes its options, freeform input and actions accessibly.
  const scan = await new AxeBuilder({ page }).include('.question-card').analyze();
  expect(scan.violations).toEqual([]);
  const cardAria = await card.ariaSnapshot();
  expect(cardAria).toContain('The agent asked a question');
  expect(cardAria).toContain('Which deployment window should I use?');
  expect(cardAria).toContain('Early window');
  expect(cardAria).toContain('Send answer');
  await writeFile(resolve(evidence, '004-question-card-aria.yml'), cardAria, 'utf8');

  // Every control is reachable by keyboard: choose an option and send.
  const option = card.getByRole('button', { name: 'Early window', exact: true });
  await option.focus();
  await expect(option).toBeFocused();
  await page.keyboard.press('Space');
  await expect(option).toHaveAttribute('aria-pressed', 'true');
  const input = card.locator('.question-input');
  await input.focus();
  await expect(input).toBeFocused();
  const send = card.getByRole('button', { name: 'Send answer', exact: true });
  await send.focus();
  await expect(send).toBeFocused();
  await page.keyboard.press('Enter');

  await expect(card).toHaveCount(0, { timeout: 20_000 });
  await expect(marker).toHaveCount(0, { timeout: 20_000 });
  await page.screenshot({ path: resolve(evidence, '004-question-answered-sidebar-cleared.png') });

  // The answer is committed: the pending set is gone and one notification
  // wake is queued with the first attempt and no retry link.
  expect(await conversationQuestions(request, bot.conversation_id)).toHaveLength(0);
  const closed = await request.get(`/api/v1/questions/${questionId}`);
  expect(closed.status()).toBe(404);
  await expect.poll(
    async () => {
      const wakes = await botWakes(request, bot.id);
      return wakes.find(item => item.trigger === 'notification'
        && item.reason.includes('Owner answered bot question'))?.id ?? null;
    },
    { timeout: 20_000 }
  ).not.toBeNull();
  const wakes = await botWakes(request, bot.id);
  const notificationWake = wakes.find(item => item.trigger === 'notification'
    && item.reason.includes('Owner answered bot question'));
  expect(notificationWake).toBeTruthy();
  expect(notificationWake?.attempt).toBe(0);
  expect(notificationWake?.retry_of).toBeNull();

  // The Settings wake panel records the notification trigger.
  await gotoSettings(page, 'bots');
  const wakePanel = page.locator(`[data-bot-wake-panel="${bot.id}"]`);
  await expect(wakePanel).toBeVisible();
  const wakeRow = wakePanel.locator(
    `.bot-wake-row[data-wake-id="${notificationWake!.id}"]`
  );
  await expect(wakeRow).toBeVisible({ timeout: 20_000 });
  await expect(wakeRow.locator('.bot-wake-trigger')).toHaveText('Notification');
  await wakePanel.scrollIntoViewIfNeeded();
  await wakePanel.screenshot({ path: resolve(evidence, '004-question-notification-wake.png') });
});

test('a second tab sees the accessible double-answer error after the first answers', async ({ page, request }) => {
  test.setTimeout(180_000);
  const bot = await createBot(request, `Double answer bot ${Date.now()}`);
  seedQuestion(
    bot,
    'Which runtime should I target?',
    ['Linux VM', 'Mac VM'],
    Date.now() + 5 * 60 * 1000
  );

  await page.goto(`/#/chat/${bot.conversation_id}`);
  const firstCard = page.locator('.question-card');
  await expect(firstCard).toBeVisible({ timeout: 20_000 });

  const secondPage = await page.context().newPage();
  try {
    await secondPage.goto(`/#/chat/${bot.conversation_id}`);
    const secondCard = secondPage.locator('.question-card');
    await expect(secondCard).toBeVisible({ timeout: 20_000 });

    await firstCard.getByRole('button', { name: 'Linux VM', exact: true }).click();
    await firstCard.getByRole('button', { name: 'Send answer', exact: true }).click();
    await expect(firstCard).toHaveCount(0, { timeout: 20_000 });

    await secondCard.getByRole('button', { name: 'Linux VM', exact: true }).click();
    await secondCard.getByRole('button', { name: 'Send answer', exact: true }).click();
    const error = secondCard.locator('[data-question-answer-error]');
    await expect(error).toBeVisible({ timeout: 20_000 });
    await expect(error).toContainText('That question was already answered.');
    await expect(secondCard.locator('[data-question-answer-error]')).toHaveAttribute('role', 'alert');
    await secondPage.screenshot({
      path: resolve(evidence, '004-question-double-answer-error.png')
    });
  } finally {
    await secondPage.close();
  }
});

test('an expired durable question keeps the card open with an accessible expired error', async ({ page, request }) => {
  test.setTimeout(180_000);
  const bot = await createBot(request, `Expired question bot ${Date.now()}`);
  const expiresAt = Date.now() + 12_000;
  seedQuestion(bot, 'Which release branch should I cut?', ['Release 1', 'Release 2'], expiresAt);

  await page.goto(`/#/chat/${bot.conversation_id}`);
  const card = page.locator('.question-card');
  await expect(card).toBeVisible({ timeout: 15_000 });
  const remaining = Math.max(0, expiresAt - Date.now());
  await page.waitForTimeout(remaining + 1_500);

  await card.getByRole('button', { name: 'Release 1', exact: true }).click();
  await card.getByRole('button', { name: 'Send answer', exact: true }).click();
  const error = card.locator('[data-question-answer-error]');
  await expect(error).toBeVisible({ timeout: 20_000 });
  await expect(error).toContainText('That question has expired.');
  await expect(error).toHaveAttribute('role', 'alert');
  await expect(card).toBeVisible();
  await page.screenshot({ path: resolve(evidence, '004-question-expired-error.png') });
  expect(await conversationQuestions(request, bot.conversation_id)).toHaveLength(0);
});

test('a paused bot saves the answer, announces that no wake was scheduled, and clears the card accessibly', async ({ page, request }) => {
  test.setTimeout(180_000);
  const bot = await createBot(request, `Paused question bot ${Date.now()}`);
  const paused = await request.post(`/api/v1/bots/${bot.id}/pause`, { headers: { Origin: origin } });
  expect(paused.status()).toBe(200);
  const questionId = seedQuestion(
    bot,
    'Which runtime should I target?',
    ['Linux VM', 'Mac VM'],
    Date.now() + 5 * 60 * 1000
  );

  await page.goto(`/#/chat/${bot.conversation_id}`);
  const card = page.locator('.question-card');
  await expect(card).toBeVisible({ timeout: 20_000 });
  const option = card.getByRole('button', { name: 'Linux VM', exact: true });
  await option.focus();
  await expect(option).toBeFocused();
  await page.keyboard.press('Space');
  await expect(option).toHaveAttribute('aria-pressed', 'true');
  const send = card.getByRole('button', { name: 'Send answer', exact: true });
  await send.focus();
  await page.keyboard.press('Enter');

  await expect(card).toHaveCount(0, { timeout: 20_000 });
  const notice = page.locator('.toast-region .toast[role="status"]');
  await expect(notice).toContainText(
    'Your answer was saved. No wake was scheduled because the bot is paused, retired, or unavailable.'
  );
  await expect(page.locator('.toast-region')).toHaveAttribute('aria-live', 'polite');
  await expect(page.locator('.toast-region .toast[role="alert"]')).toHaveCount(0);
  expect(await conversationQuestions(request, bot.conversation_id)).toHaveLength(0);
  expect(await botWakes(request, bot.id)).toHaveLength(0);
  const question = await request.get(`/api/v1/questions/${questionId}`);
  expect(question.status()).toBe(404);
});
