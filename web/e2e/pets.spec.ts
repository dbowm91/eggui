import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { mockProviderUrl } from './test-config';

// Pets M001: the companion that follows a bot. It is pixel art in the
// sidebar, it opens onto the screen, it is dragged wherever the owner wants
// it, it says what the bot said, it keeps what the owner has not read and
// it can be hidden again from its own menu.

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const mockBaseUrl = mockProviderUrl;

// One test below sends six chat turns and waits up to 30s for each answer, so
// the inner waits alone can consume 180s before the pet assertions run. The
// file budget has to exceed the sum of its own inner timeouts.
test.describe.configure({ timeout: 300_000 });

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
async function bindModel(
  request: APIRequestContext,
  botId: string,
  connectionId: string,
  model = 'bot-model'
) {
  const patched = await request.patch(`/api/v1/bots/${botId}`, {
    headers,
    data: { model_connection_id: connectionId, model_id: model }
  });
  expect(patched.status()).toBe(200);
}

/** The chat talks with the bot's model, so the replies are the ones the pet says. */
async function chooseModel(page: Page, connectionName: string, model = 'bot-model') {
  await page.locator('.model-picker-trigger').click();
  await expect(page.locator('.model-picker-content')).toBeVisible();
  const picker = page.locator('.model-picker-content');
  const connections = picker.locator('.model-picker-connections button');
  await expect(connections.first()).toBeVisible();
  const connection = connections.filter({ hasText: connectionName }).first();
  await (await connection.count() ? connection : connections.first()).dispatchEvent('click');
  const option = picker.locator('.model-option').filter({ hasText: model }).first();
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

/** The dock is only there while the owner is near the pet. */
async function hoverPet(page: Page) {
  await page.locator('.pet-sprite-button').hover();
  await expect(page.locator('.pet.is-docked')).toBeVisible();
}

/** The owner writes to the bot from the pet's own composer. */
async function writeAtPet(page: Page, text: string) {
  await page.getByRole('button', { name: 'Write to Pet Bot' }).click();
  await page.locator('.pet-composer-input').fill(text);
  await page.locator('.pet-composer-send').click();
  // Escape folds the dock back to its icons, so the bell is there to be seen.
  await page.keyboard.press('Escape');
}

test('the bot icon is a pet that opens onto the screen', async ({ page, request }) => {
  await createConnection(request);
  const bot = await createBot(request, 'Pet Bot');
  await page.goto(`/#/chat/${bot.conversation_id}`);
  const icon = petIcon(page, bot.id);
  await expect(icon).toBeVisible();
  // The icon is the pet itself: the pigeon that ships is a sheet of cells,
  // and the icon shows one cell of it.
  const cell = icon.locator('.pet-sprite--atlas');
  expect(await cell.count()).toBe(1);
  // The sheet is really drawn, not only placed: the picture is there and the
  // server has it.
  const sheetUrl = await cell.evaluate(
    element => getComputedStyle(element).backgroundImage.match(/url\("?([^")]+)"?\)/)?.[1] ?? ''
  );
  expect(sheetUrl).toContain('.png');
  expect((await request.get(sheetUrl)).status()).toBe(200);
  await openPet(page, bot.id);
  await expect(page.locator('.pet')).toBeVisible();
  // The pet is hidden from its own menu, not from a button on the sprite.
  await page.locator('.pet-sprite-button').click({ button: 'right' });
  await expect(page.getByRole('menuitem', { name: 'Hide the pet' })).toBeVisible();
});

test('the pet menu offers the pets, and the owner picks one', async ({ page, request }) => {
  await createConnection(request);
  const bot = await createBot(request, 'Pet Bot');
  await page.goto(`/#/chat/${bot.conversation_id}`);
  await openPet(page, bot.id);
  await page.locator('.pet-sprite-button').click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Choose a pet' }).click();

  const picker = page.locator('.pet-picker');
  await expect(picker).toBeVisible();
  // The pet that ships and the ones that came with it are both there.
  await expect(picker.getByRole('button', { name: 'Pigeon', exact: true })).toBeVisible();
  await expect(picker.getByRole('button', { name: 'Egg', exact: true })).toBeVisible();

  // The owner picks the other one, and the pet is drawn as that one.
  await picker.getByRole('button', { name: 'Egg', exact: true }).click();
  const cell = page.locator('.pet-sprite-button .pet-sprite--atlas');
  await expect(cell).toBeVisible();
  const sheetUrl = await cell.evaluate(
    element =>
      getComputedStyle(element).backgroundImage.match(/url\(["']?([^"')]+)["']?\)/)?.[1] ?? ''
  );
  expect(sheetUrl).toContain('egg');
});

test('the pets that ship with the app are there to choose', async ({ page, request }) => {
  await createConnection(request);
  const bot = await createBot(request, 'Pet Bot');
  await page.goto(`/#/chat/${bot.conversation_id}`);
  await openPet(page, bot.id);
  await page.locator('.pet-sprite-button').click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Choose a pet' }).click();

  const picker = page.locator('.pet-picker');
  await expect(picker).toBeVisible();
  for (const name of ['Percy', 'Inky', 'Ferris the Crab', 'Egg']) {
    await expect(picker.getByRole('button', { name, exact: true })).toBeVisible();
  }
  // The sheet of each pet is a picture of its own, so the picture is only
  // there once the sheet has arrived.
  await page.waitForLoadState('networkidle');
  await page.screenshot({ path: resolve(process.cwd(), '../target/pet-picker-bundled.png') });

  // The owner picks one of them, and the pet is drawn from that sheet.
  await picker.getByRole('button', { name: 'Ferris the Crab', exact: true }).click();
  const cell = page.locator('.pet-sprite-button .pet-sprite--atlas');
  await expect(cell).toBeVisible();
  const sheetUrl = await cell.evaluate(
    element =>
      getComputedStyle(element).backgroundImage.match(/url\(["']?([^"')]+)["']?\)/)?.[1] ?? ''
  );
  expect(sheetUrl).toContain('ferris-the-crab');

  // The sheet really is a sheet of the atlas, so the pet is drawn from the
  // right cells rather than from a picture of the wrong size.
  const size = await page.evaluate(
    url =>
      new Promise<{ width: number; height: number }>(resolve => {
        const image = new Image();
        image.onload = () => resolve({ width: image.naturalWidth, height: image.naturalHeight });
        image.onerror = () => resolve({ width: 0, height: 0 });
        image.src = url;
      }),
    sheetUrl
  );
  expect(size).toEqual({ width: 1536, height: 2288 });
});

test('a pet the owner brings is served to every browser', async ({ page, request }) => {
  await createConnection(request);
  const bot = await createBot(request, 'Pet Bot');
  await page.goto(`/#/chat/${bot.conversation_id}`);
  await openPet(page, bot.id);
  await page.locator('.pet-sprite-button').click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Choose a pet' }).click();
  const picker = page.locator('.pet-picker');
  await expect(picker).toBeVisible();

  // The owner brings a pet of their own: a sheet in the atlas format.
  await picker.locator('input[type="file"]').setInputFiles(
    resolve(process.cwd(), 'src/lib/pets/assets/pigeon.png')
  );
  await expect(picker.getByRole('button', { name: 'Pigeon yours' })).toBeVisible({ timeout: 30_000 });

  // The server holds it, so another browser on the machine finds it too.
  const listed = await (await request.get('/api/v1/pets')).json() as { id: string }[];
  expect(listed.map(pet => pet.id)).toContain('uploaded-pigeon');
  const sheet = await request.get('/api/v1/pets/uploaded-pigeon/spritesheet');
  expect(sheet.status()).toBe(200);
  expect(sheet.headers()['content-type']).toContain('image/png');

  // The owner takes it away again.
  await page.getByRole('button', { name: 'Remove Pigeon' }).click();
  await expect(picker.getByRole('button', { name: 'Pigeon yours' })).toHaveCount(0);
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
  await page.locator('.pet-sprite-button').click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Hide the pet' }).click();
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

  // The dock is only there while the owner is near the pet.
  await expect(page.locator('.pet-composer')).toHaveCount(0);
  await hoverPet(page);
  await expect(page.getByRole('button', { name: 'Write to Pet Bot' })).toBeVisible();
  await writeAtPet(page, 'What is next?');

  const bubble = page.locator('.pet-bubble');
  await expect(bubble).toContainText('Noted.', { timeout: 30_000 });
  await page.screenshot({ path: resolve(process.cwd(), '../target/pet-with-bubble.png') });
  await bubble.click();
  await expect(page).toHaveURL(new RegExp(bot.conversation_id));
});

test('the pet reaches the top of the screen and its bubble stays on it', async ({ page, request }) => {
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
  await hoverPet(page);
  await writeAtPet(page, 'What is next?');

  const bubble = page.locator('.pet-bubble');
  await expect(bubble).toContainText('Noted.', { timeout: 30_000 });

  // Drag the pet to the very top of the screen.
  const sprite = (await page.locator('.pet-sprite-button').boundingBox())!;
  await page.mouse.move(sprite.x + sprite.width / 2, sprite.y + sprite.height / 2);
  await page.mouse.down();
  await page.mouse.move(sprite.x + sprite.width / 2, sprite.y + sprite.height / 2 - 700, { steps: 12 });
  await page.mouse.up();

  // The pet is at the top: it is not held below the bar of the app.
  const pet = (await page.locator('.pet').boundingBox())!;
  expect(pet.y).toBeLessThanOrEqual(1);
  expect(pet.y).toBeGreaterThanOrEqual(0);

  // The bubble says under the pet, and the whole of it is on the screen.
  const said = (await bubble.boundingBox())!;
  expect(said.y).toBeGreaterThanOrEqual(0);
  expect(said.y + said.height).toBeLessThanOrEqual(page.viewportSize()!.height);
  expect(said.y).toBeGreaterThanOrEqual(pet.y + pet.height - 4);
  await page.screenshot({ path: resolve(process.cwd(), '../target/pet-at-the-top.png') });
});

test('the dock counts what the bot said while the owner was elsewhere', async ({ page, request }) => {
  const connection = await createConnection(request);
  const bot = await createBot(request, 'Pet Bot');
  await bindModel(request, bot.id, connection.id);
  await page.goto(`/#/chat/${bot.conversation_id}`);
  await chooseModel(page, connection.name);
  await page.locator('#message-draft').fill('Hello there.');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect(page.locator('.message.message--assistant').last()).toContainText('Noted.', { timeout: 30_000 });

  const other = await createConversation(request);
  await page.goto(`/#/chat/${other}`);
  await openPet(page, bot.id);
  await hoverPet(page);
  // Nothing is waiting yet, so there is no bell.
  await expect(page.getByRole('button', { name: /alerts from Pet Bot/ })).toHaveCount(0);

  await writeAtPet(page, 'What is next?');
  await expect(page.locator('.pet-bubble')).toContainText('Noted.', { timeout: 30_000 });
  await hoverPet(page);
  await expect(page.getByRole('button', { name: '1 alert from Pet Bot' })).toBeVisible();
});

test('the notifications are a stack that opens the message they are about', async ({ page, request }) => {
  const connection = await createConnection(request);
  const bot = await createBot(request, 'Pet Bot');
  await bindModel(request, bot.id, connection.id);
  await page.goto(`/#/chat/${bot.conversation_id}`);
  await chooseModel(page, connection.name);
  await page.locator('#message-draft').fill('Hello there.');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect(page.locator('.message.message--assistant').last()).toContainText('Noted.', { timeout: 30_000 });

  const other = await createConversation(request);
  await page.goto(`/#/chat/${other}`);
  await openPet(page, bot.id);
  await hoverPet(page);
  await writeAtPet(page, 'What is next?');
  await expect(page.locator('.pet-bubble')).toContainText('Noted.', { timeout: 30_000 });
  await hoverPet(page);

  await page.getByRole('button', { name: '1 alert from Pet Bot' }).click();
  await expect(page.locator('.pet-alert-stack')).toBeVisible();
  await page.locator('.pet-alert-stack').click();
  await expect(page.locator('.pet-alert-text')).toContainText('Noted.');
  await page.locator('.pet-alert-text').click();
  await expect(page).toHaveURL(new RegExp(bot.conversation_id));
});

test('the chat window shows the conversation and answers in it', async ({ page, request }) => {
  const connection = await createConnection(request);
  const bot = await createBot(request, 'Pet Bot');
  await bindModel(request, bot.id, connection.id);
  await page.goto(`/#/chat/${bot.conversation_id}`);
  await chooseModel(page, connection.name);
  await page.locator('#message-draft').fill('Hello there.');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect(page.locator('.message.message--assistant').last()).toContainText('Noted.', { timeout: 30_000 });

  const other = await createConversation(request);
  await page.goto(`/#/chat/${other}`);
  await openPet(page, bot.id);
  await hoverPet(page);
  await page.getByRole('button', { name: 'Open the chat with Pet Bot' }).click();

  const window = page.locator('.pet-chat');
  await expect(window).toBeVisible();
  await expect(window.locator('.pet-chat-bubble').filter({ hasText: 'Hello there.' })).toBeVisible({ timeout: 15_000 });
  await expect(window.locator('.pet-chat-bubble').filter({ hasText: 'Noted.' })).toBeVisible();

  // The messages float over the pet and the input box sits under it, and the
  // whole of it is on the screen.
  const pet = (await page.locator('.pet').boundingBox())!;
  const chat = (await window.boundingBox())!;
  const composer = (await page.locator('.pet-composer').boundingBox())!;
  expect(chat.y + chat.height).toBeLessThanOrEqual(pet.y + 4);
  expect(composer.y).toBeGreaterThanOrEqual(pet.y + pet.height - 4);
  expect(chat.y).toBeGreaterThanOrEqual(0);
  expect(chat.y + chat.height).toBeLessThanOrEqual(page.viewportSize()!.height);

  await page.locator('.pet-composer-input').fill('And after that?');
  await page.locator('.pet-composer-send').click();
  await expect(window.locator('.pet-chat-row--user').filter({ hasText: 'And after that?' })).toBeVisible();
  await page.screenshot({ path: resolve(process.cwd(), '../target/pet-chat-window.png') });
});

test('the chat window shows the history of the bot and scrolls through it', async ({ page, request }) => {
  const connection = await createConnection(request);
  const bot = await createBot(request, 'Pet Bot');
  await bindModel(request, bot.id, connection.id);
  await page.goto(`/#/chat/${bot.conversation_id}`);
  await chooseModel(page, connection.name);

  // The bubble that streams the answer in is also a `.message--assistant`, so
  // counting it lets the loop move on before the answer is stored. The next
  // click then lands while the send control has already turned into "Stop
  // response" and cancels the run instead of sending the next question. Only
  // settled answers count.
  const answers = page.locator('.message.message--assistant:not(.streaming-message)');
  const send = page.getByRole('button', { name: 'Send message', exact: true });
  // Count from the settled history, not from whatever happens to be on screen
  // while the page loads: a baseline sampled one message short makes every
  // later wait pass on the message before it.
  await expect(answers).toHaveCount(1);
  // A conversation with more turns than the window has room for.
  for (let index = 0; index < 6; index += 1) {
    const answered = await answers.count();
    await page.locator('#message-draft').fill(`Question number ${index}`);
    await send.click();
    // The bot answers before the next question is asked.
    await expect(answers).toHaveCount(answered + 1, {
      timeout: 30_000
    });
  }

  const other = await createConversation(request);
  await page.goto(`/#/chat/${other}`);
  await openPet(page, bot.id);
  await hoverPet(page);
  await page.getByRole('button', { name: 'Open the chat with Pet Bot' }).click();

  const scroller = page.locator('.pet-chat-scroll');
  await expect(scroller).toBeVisible();
  await expect(page.locator('.pet-chat-bubble').filter({ hasText: 'Question number 5' })).toBeVisible({
    timeout: 15_000
  });

  // The window is a window: there is more history above than fits, and the
  // scrollbar that says so is there.
  const measure = await scroller.evaluate(element => {
    const thumb = getComputedStyle(element, '::-webkit-scrollbar-thumb').backgroundColor;
    return {
      scrollHeight: element.scrollHeight,
      clientHeight: element.clientHeight,
      thumb
    };
  });
  expect(measure.scrollHeight).toBeGreaterThan(measure.clientHeight);
  expect(measure.thumb).not.toBe('rgba(0, 0, 0, 0)');

  // Scrolling up reaches the oldest turn in the window, and it stays
  // there: the window follows the conversation, not the owner.
  await scroller.evaluate(element => (element.scrollTop = 0));
  await page.waitForTimeout(1500);
  const scrolled = await scroller.evaluate(element => ({
    top: element.scrollTop,
    max: element.scrollHeight - element.clientHeight
  }));
  expect(scrolled.top).toBe(0);
  // The oldest turn of the window is on the screen, not merely in the page.
  const firstTurn = (await page.locator('.pet-chat-row').first().boundingBox())!;
  const frame = (await scroller.boundingBox())!;
  expect(firstTurn.y).toBeGreaterThanOrEqual(frame.y - 1);
  expect(firstTurn.y).toBeLessThanOrEqual(frame.y + frame.height);
  await page.screenshot({ path: resolve(process.cwd(), '../target/pet-chat-history.png') });

  // A turn that arrives while the owner reads further up waits at the end
  // of the conversation, and the window says so. A turn that arrives out
  // of sight must never look like a turn that never came.
  await page.locator('.pet-composer-input').fill('And one more thing?');
  await page.locator('.pet-composer-send').click();
  const cue = page.locator('.pet-chat-new');
  await expect(cue).toBeVisible({ timeout: 15_000 });
  // The owner is still reading: the window did not take the place they
  // chose.
  const stillThere = await scroller.evaluate(element => element.scrollTop);
  expect(stillThere).toBe(0);
  await cue.click();
  const newest = (await page
    .locator('.pet-chat-row--user')
    .filter({ hasText: 'And one more thing?' })
    .boundingBox())!;
  expect(newest.y).toBeGreaterThanOrEqual(frame.y - 1);
  expect(newest.y + newest.height).toBeLessThanOrEqual(frame.y + frame.height + 1);
});

test('the window carries a long answer and says the bot is working', async ({ page, request }) => {
  const connection = await createConnection(request);
  const bot = await createBot(request, 'Pet Bot');
  // A model that answers in steps, slowly enough for the pet to show that
  // the bot is working while it works.
  await bindModel(request, bot.id, connection.id, 'bot-steps-model');
  await page.goto(`/#/chat/${bot.conversation_id}`);
  await chooseModel(page, connection.name, 'bot-steps-model');
  await page.locator('#message-draft').fill('Give me the plan.');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect(page.locator('.message.message--assistant').last()).toContainText('That is the whole answer.', {
    timeout: 30_000
  });

  const other = await createConversation(request);
  await page.goto(`/#/chat/${other}`);
  await openPet(page, bot.id);
  await hoverPet(page);
  await page.getByRole('button', { name: 'Open the chat with Pet Bot' }).click();

  const window = page.locator('.pet-chat');
  await expect(window).toBeVisible();
  // The whole answer is in the window, not only its first line.
  await expect(window.locator('.pet-chat-bubble').filter({ hasText: 'That is the whole answer.' })).toBeVisible({
    timeout: 15_000
  });
  await expect(window.locator('.pet-chat-bubble').filter({ hasText: 'Step two' })).toBeVisible();
  await expect(window.locator('.pet-chat-bubble').filter({ hasText: 'Give me the plan.' })).toBeVisible();

  // The bot works, and the window says so while it works: the owner is
  // waiting for the answer and does not have to watch the chat to know.
  await page.locator('.pet-composer-input').fill('And again?');
  await page.locator('.pet-composer-send').click();
  await expect(window.locator('.pet-chat-thinking')).toBeVisible({ timeout: 15_000 });
  // The dots go away when the answer is there.
  await expect(window.locator('.pet-chat-thinking')).toHaveCount(0, { timeout: 30_000 });
  await expect(
    window.locator('.pet-chat-bubble').filter({ hasText: 'That is the whole answer.' })
  ).toHaveCount(2, { timeout: 30_000 });
  await page.screenshot({ path: resolve(process.cwd(), '../target/pet-chat-thinking.png') });
});

test('the chat window asks for the transcript now and then, not for ever', async ({ page, request }) => {
  const connection = await createConnection(request);
  const bot = await createBot(request, 'Pet Bot');
  await bindModel(request, bot.id, connection.id);
  await page.goto(`/#/chat/${bot.conversation_id}`);
  await chooseModel(page, connection.name);
  await page.locator('#message-draft').fill('Hello there.');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect(page.locator('.message.message--assistant').last()).toContainText('Noted.', { timeout: 30_000 });

  let asked = 0;
  page.on('request', req => {
    if (req.url().includes('/messages?limit=40')) asked += 1;
  });

  const other = await createConversation(request);
  await page.goto(`/#/chat/${other}`);
  await openPet(page, bot.id);
  await hoverPet(page);
  await page.getByRole('button', { name: 'Open the chat with Pet Bot' }).click();
  await expect(page.locator('.pet-chat-bubble').filter({ hasText: 'Noted.' })).toBeVisible({ timeout: 15_000 });

  // The window looks for new turns now and then. A window that asked for
  // the same transcript again and again would keep the owner from reading
  // it, and would keep the server busy for as long as it was open.
  await page.waitForTimeout(5000);
  expect(asked).toBeLessThan(5);
});

test('the messages go under the pet when the pet is too high for them', async ({ page, request }) => {
  const connection = await createConnection(request);
  const bot = await createBot(request, 'Pet Bot');
  await bindModel(request, bot.id, connection.id);
  await page.goto(`/#/chat/${bot.conversation_id}`);
  await chooseModel(page, connection.name);
  await page.locator('#message-draft').fill('Hello there.');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect(page.locator('.message.message--assistant').last()).toContainText('Noted.', { timeout: 30_000 });

  const other = await createConversation(request);
  await page.goto(`/#/chat/${other}`);
  await openPet(page, bot.id);
  await hoverPet(page);
  await page.getByRole('button', { name: 'Open the chat with Pet Bot' }).click();
  await expect(page.locator('.pet-chat-bubble').filter({ hasText: 'Noted.' })).toBeVisible({ timeout: 15_000 });

  // The pet is dragged to the top of the screen, where the messages no
  // longer fit over it.
  const sprite = (await page.locator('.pet-sprite-button').boundingBox())!;
  await page.mouse.move(sprite.x + sprite.width / 2, sprite.y + sprite.height / 2);
  await page.mouse.down();
  await page.mouse.move(sprite.x + sprite.width / 2, sprite.y + sprite.height / 2 - 700, { steps: 12 });
  await page.mouse.up();

  // The messages go under the pet, above the input box, and all of it is
  // still on the screen.
  const pet = (await page.locator('.pet').boundingBox())!;
  const chat = (await page.locator('.pet-chat').boundingBox())!;
  const composer = (await page.locator('.pet-composer').boundingBox())!;
  expect(chat.y).toBeGreaterThanOrEqual(pet.y + pet.height - 4);
  expect(composer.y).toBeGreaterThanOrEqual(chat.y + chat.height - 4);
  expect(chat.y + chat.height).toBeLessThanOrEqual(page.viewportSize()!.height);
  await page.screenshot({ path: resolve(process.cwd(), '../target/pet-chat-window-high.png') });
});
