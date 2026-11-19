import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { mockProviderUrl } from './test-config';

// Pets M001: the companion that follows a bot. It is pixel art in the
// sidebar, it opens onto the screen, it is dragged wherever the owner wants
// it, it says what the bot said and it can be hidden again.

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const mockBaseUrl = mockProviderUrl;

test.describe.configure({ timeout: 180_000 });

type BotPayload = { id: string; name: string; conversation_id: string };

test.beforeEach(async ({ request }) => {
  const bots = await (await request.get('/api/v1/bots')).json() as BotPayload[];
  for (const bot of bots) {
    await request.delete(`/api/v1/bots/${bot.id}`, { headers: { Origin: origin } });
  }
});

async function createConnection(request: APIRequestContext) {
  const created = await request.post('/api/v1/connections', {
    headers,
    data: { name: `Pet mock ${Date.now()}-${Math.random().toString(16).slice(2, 8)}`, base_url: mockBaseUrl }
  });
  expect(created.status()).toBe(201);
  return await created.json() as { id: string; name: string };
}

async function createBot(request: APIRequestContext, name: string): Promise<BotPayload> {
  const created = await request.post('/api/v1/bots', { headers, data: { name } });
  expect(created.status()).toBe(201);
  return await created.json() as BotPayload;
}

/** The bot talks with this model, so its replies are the ones the pet says. */
async function bindModel(request: APIRequestContext, botId: string, connectionId: string) {
  const patched = await request.patch(`/api/v1/bots/${botId}`, {
    headers,
    data: { model_connection_id: connectionId, model_id: 'bot-model' }
  });
  expect(patched.status()).toBe(200);
}

/** The chat talks with the bot's model, so the replies are the ones the pet says. */
async function chooseModel(page: Page, connectionName: string) {
  await page.locator('.model-picker-trigger').click();
  await expect(page.locator('.model-picker-content')).toBeVisible();
  const picker = page.locator('.model-picker-content');
  const connections = picker.locator('.model-picker-connections button');
  await expect(connections.first()).toBeVisible();
  const connection = connections.filter({ hasText: connectionName }).first();
  await (await connection.count() ? connection : connections.first()).dispatchEvent('click');
  const option = picker.locator('.model-option').filter({ hasText: 'bot-model' }).first();
  await expect(option).toBeVisible({ timeout: 15_000 });
  await option.dispatchEvent('click');
  await expect(picker).toHaveCount(0);
}

async function createConversation(request: APIRequestContext): Promise<string> {
  const created = await request.post('/api/v1/conversations', { headers, data: {} });
  expect(created.status()).toBe(201);
  return (await created.json() as { id: string }).id;
}

function petIcon(page: Page, botId: string) {
  return page.locator(`.sidebar-nav .bot-row[data-bot-id="${botId}"] .bot-pet`);
}

async function openPet(page: Page, botId: string) {
  await petIcon(page, botId).click();
  await expect(page.locator('.pet')).toBeVisible();
}

test('the bot icon is a pixel art pet that opens onto the screen', async ({ page, request }) => {
  await createConnection(request);
  const bot = await createBot(request, 'Pet Bot');
  await page.goto(`/#/chat/${bot.conversation_id}`);
  const icon = petIcon(page, bot.id);
  await expect(icon).toBeVisible();
  // The icon is drawn, not an image: it is a grid of coloured rectangles.
  expect(await icon.locator('svg rect').count()).toBeGreaterThan(0);
  await openPet(page, bot.id);
  await expect(page.getByRole('button', { name: `Hide ${bot.name}'s pet` })).toBeVisible();
});

test('the pet is dragged around the screen and can be hidden', async ({ page, request }) => {
  await createConnection(request);
  const bot = await createBot(request, 'Pet Bot');
  await page.goto(`/#/chat/${bot.conversation_id}`);
  await openPet(page, bot.id);
  const pet = page.locator('.pet');
  const before = await pet.evaluate(el => (el as HTMLElement).style.left);
  const box = await page.locator('.pet-sprite-button').boundingBox();
  expect(box).toBeTruthy();
  await page.mouse.move(box!.x + box!.width / 2, box!.y + box!.height / 2);
  await page.mouse.down();
  await page.mouse.move(box!.x + box!.width / 2 - 140, box!.y + box!.height / 2 - 80, { steps: 10 });
  await page.mouse.up();
  const after = await pet.evaluate(el => (el as HTMLElement).style.left);
  expect(after).not.toBe(before);
  await page.getByRole('button', { name: `Hide ${bot.name}'s pet` }).click();
  await expect(page.locator('.pet')).toHaveCount(0);
});

test('the pet says what the bot said and the message opens the bot chat', async ({ page, request }) => {
  const connection = await createConnection(request);
  const bot = await createBot(request, 'Pet Bot');
  await bindModel(request, bot.id, connection.id);
  // The bot speaks once, so the pet has a baseline and not a first impression.
  await page.goto(`/#/chat/${bot.conversation_id}`);
  await chooseModel(page, connection.name);
  await page.locator('#message-draft').fill('Hello there.');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect(page.locator('.message.message--assistant').last()).toContainText('Noted.', { timeout: 30_000 });

  // Leave the bot's chat, so the pet's message has to bring the owner back.
  const other = await createConversation(request);
  await page.goto(`/#/chat/${other}`);
  await openPet(page, bot.id);
  await expect(page.locator('.pet-bubble')).toHaveCount(0);

  // The composer only appears while the owner is near the pet.
  const composer = page.locator('.pet-composer');
  await expect(composer).not.toBeVisible();
  await page.locator('.pet-sprite-button').hover();
  await expect(composer).toBeVisible();
  await page.locator('.pet-composer-input').fill('What is next?');
  await page.getByRole('button', { name: 'Send', exact: true }).click();

  const bubble = page.locator('.pet-bubble');
  await expect(bubble).toContainText('Noted.', { timeout: 30_000 });
  await page.screenshot({ path: resolve(process.cwd(), '../target/pet-with-bubble.png') });
  await bubble.click();
  await expect(page).toHaveURL(new RegExp(bot.conversation_id));
});
