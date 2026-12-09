import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { mockProviderUrl } from './test-config';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/chat/010/screenshots');
const evidence022 = resolve(process.cwd(), '../plans/closure/chat/022/screenshots');

test.describe.configure({ timeout: 120_000 });

async function createConnection(request: APIRequestContext) {
  const created = await request.post('/api/v1/connections', {
    headers,
    data: { name: `Question mock ${Date.now()}-${Math.random().toString(16).slice(2, 8)}`, base_url: mockProviderUrl }
  });
  expect(created.status()).toBe(201);
  return await created.json() as { id: string; name: string };
}

async function chooseModel(page: Page, connectionName: string, modelId: string) {
  await page.locator('.model-picker-trigger').click();
  const picker = page.locator('.model-picker-content');
  await expect(picker).toBeVisible();
  const connections = picker.locator('.model-picker-connections button');
  await expect(connections.first()).toBeVisible();
  const connection = connections.filter({ hasText: connectionName }).first();
  await (await connection.count() ? connection : connections.first()).dispatchEvent('click');
  const option = picker.locator('.model-option').filter({ hasText: modelId }).first();
  await expect(option).toBeVisible({ timeout: 15_000 });
  await option.dispatchEvent('click');
  await expect(picker).toHaveCount(0);
}

async function newChat(page: Page) {
  await page.locator('.sidebar-primary').getByRole('button', { name: 'New chat', exact: true }).click();
  await expect(page).toHaveURL(/#\/chat$/);
  const created = await page.context().request.post('/api/v1/conversations', { headers, data: {} });
  expect(created.status()).toBe(201);
  const conversation = await created.json() as { id: string };
  await page.goto(`/#/chat/${conversation.id}`);
  // The client binds the conversation only after it has applied the route.
  // A message sent before that lands on a conversation the client makes for
  // itself, so wait for the header that marks the route as applied.
  await expect(page.locator('.chat-header')).toBeVisible({ timeout: 30_000 });
  return conversation.id;
}

test('an agent asks structured questions and the answers continue the run', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const connection = await createConnection(request);
  await page.goto('/');
  await newChat(page);
  await chooseModel(page, connection.name, 'question-model');

  await page.locator('#message-draft').fill('Set up the release plan.');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();

  // The card asks the first question and offers the agent's choices.
  const card = page.locator('.question-card');
  await expect(card).toBeVisible({ timeout: 30_000 });
  await expect(card).toContainText('Which runtime should I target?');
  await expect(card).toContainText('Question 1 of 2');
  await page.screenshot({ path: resolve(evidence, '01-question-card-desktop.png'), fullPage: false });

  await card.getByRole('button', { name: 'Linux VM', exact: true }).click();
  await card.getByRole('button', { name: 'Next question', exact: true }).click();
  await expect(card).toContainText('How urgent is this?');
  await expect(card).toContainText('Question 2 of 2');

  await card.getByRole('button', { name: 'Now', exact: true }).click();
  await card.getByRole('button', { name: 'Send 2 answers', exact: true }).click();

  // The answers wake the run and the agent continues with them.
  await expect(page.locator('.question-card')).toHaveCount(0, { timeout: 30_000 });
  await expect(page.locator('.message--assistant').last()).toContainText('Linux VM', { timeout: 30_000 });
  await page.screenshot({ path: resolve(evidence, '02-question-answered-desktop.png'), fullPage: false });
});

test('a question can be skipped and the agent continues', async ({ page, request }) => {
  const connection = await createConnection(request);
  await page.goto('/');
  await newChat(page);
  await chooseModel(page, connection.name, 'question-model');

  await page.locator('#message-draft').fill('Set up the release plan.');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();

  const card = page.locator('.question-card');
  await expect(card).toBeVisible({ timeout: 30_000 });
  await card.getByRole('button', { name: 'Skip all and continue', exact: true }).click();

  await expect(page.locator('.question-card')).toHaveCount(0, { timeout: 30_000 });
  await expect(page.locator('.message--assistant').last()).toContainText('Thanks for the answers.', { timeout: 30_000 });
});

test('a free-form question survives a reload and can still be answered', async ({ page, request }) => {
  await mkdir(evidence022, { recursive: true });
  const errors: string[] = [];
  page.on('pageerror', error => errors.push(error.message));
  const connection = await createConnection(request);
  await page.goto('/');
  await newChat(page);
  await chooseModel(page, connection.name, 'freeform-question-model');

  await page.locator('#message-draft').fill('Set up the release plan.');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();

  // The agent asks a question with no choices, so the card is free-form.
  const card = page.locator('.question-card');
  await expect(card).toBeVisible({ timeout: 30_000 });
  await expect(card).toContainText('What would you like to call me?');
  await expect(card.locator('.question-option')).toHaveCount(0);

  // A reload must find the card again. The server omits the empty options
  // list from the payload and the card reads that key.
  await page.reload();
  await expect(page.locator('.question-card')).toBeVisible({ timeout: 30_000 });
  await expect(page.locator('.question-card')).toContainText('What would you like to call me?');
  await expect(page.locator('.question-card textarea.question-input')).toBeVisible();
  await page.screenshot({ path: resolve(evidence022, '01-freeform-question-after-reload.png'), fullPage: false });

  await page.locator('.question-card textarea.question-input').fill('Call me Pip.');
  await page.getByRole('button', { name: 'Send answer', exact: true }).click();

  // The answer wakes the run and the agent continues with it.
  await expect(page.locator('.question-card')).toHaveCount(0, { timeout: 30_000 });
  await expect(page.locator('.message--assistant').last()).toContainText('Pip', { timeout: 30_000 });
  expect(errors).toEqual([]);
  await page.screenshot({ path: resolve(evidence022, '02-freeform-question-answered.png'), fullPage: false });
});
