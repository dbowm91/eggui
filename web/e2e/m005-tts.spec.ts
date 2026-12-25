import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { gotoSettings } from './settings-nav';
import { mockProviderOrigin, mockProviderUrl } from './test-config';

// Read aloud is a manual, configured-only path. These gates drive the real
// server and mock provider: configure TTS in Settings, play and stop a chat
// reply, read a Space page without its fenced code, and prove a bot reply never
// speaks until the owner presses the button.

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidenceOverride = process.env.EGGUI_M005_EVIDENCE_DIR;
const evidence = evidenceOverride
  ?? resolve(process.cwd(), '../plans/closure/provider/005/screenshots');

// Closure screenshots are Chromium evidence. Cross-browser runs keep the same
// assertions without overwriting those files unless a directory is supplied.
function evidencePath(browserName: string, name: string): string | null {
  if (browserName !== 'chromium' && !evidenceOverride) return null;
  return resolve(evidence, name);
}

type ConnectionRecord = { id: string; name: string };
type ProbeSnapshot = { plays: number; lastSrc: string; paused: boolean | null; revokes: string[] };

async function createConnection(request: APIRequestContext): Promise<ConnectionRecord> {
  const created = await request.post('/api/v1/connections', {
    headers,
    data: { name: `M005 TTS ${Date.now()}-${Math.random().toString(16).slice(2, 6)}`, base_url: mockProviderUrl }
  });
  expect(created.status()).toBe(201);
  return await created.json() as ConnectionRecord;
}

async function clearTtsSettings(request: APIRequestContext) {
  const response = await request.patch('/api/v1/settings', {
    headers,
    data: { tts_connection_id: '', tts_model: '', tts_voice: '' }
  });
  expect(response.status(), await response.text()).toBe(200);
}

async function configureTtsViaApi(request: APIRequestContext, connectionId: string) {
  const response = await request.patch('/api/v1/settings', {
    headers,
    data: { tts_connection_id: connectionId, tts_model: 'tts-model', tts_voice: 'fixture-voice' }
  });
  expect(response.status(), await response.text()).toBe(200);
}

async function chooseModel(page: Page, connectionName: string, modelId: string) {
  await page.locator('.model-picker-trigger').click();
  await expect(page.locator('.model-picker-content')).toBeVisible();
  const picker = page.locator('.model-picker-content');
  const connection = picker.locator('.model-picker-connections').getByRole('button', { name: connectionName, exact: true });
  if (await connection.count()) await connection.dispatchEvent('click');
  const option = picker.locator('.model-option').filter({ hasText: modelId }).first();
  await expect(option).toBeVisible({ timeout: 15_000 });
  await option.dispatchEvent('click');
  await expect(picker).toHaveCount(0);
}

// The fixture WAV is short. The probe records playback and revocation without
// changing the shared mock provider: it slows the clip so the playing state is
// observable, and keeps window state across the SPA navigation.
async function installAudioProbe(page: Page) {
  await page.addInitScript(() => {
    const state: { plays: number; lastSrc: string; revokes: string[]; audio: HTMLAudioElement | null } = {
      plays: 0,
      lastSrc: '',
      revokes: [],
      audio: null
    };
    (window as unknown as { __readAloudProbe: typeof state }).__readAloudProbe = state;
    const originalPlay = HTMLMediaElement.prototype.play;
    HTMLMediaElement.prototype.play = function (this: HTMLMediaElement) {
      state.plays += 1;
      state.lastSrc = this.src;
      state.audio = this as HTMLAudioElement;
      try {
        this.playbackRate = 0.0625;
      } catch {
        // Playback rate is only a test aid; the clip still plays.
      }
      return originalPlay.call(this);
    };
    const originalRevoke = URL.revokeObjectURL.bind(URL);
    URL.revokeObjectURL = (url: string | URL) => {
      state.revokes.push(String(url));
      return originalRevoke(url);
    };
  });
}

async function probe(page: Page): Promise<ProbeSnapshot> {
  return page.evaluate(() => {
    const state = (window as unknown as {
      __readAloudProbe?: { plays: number; lastSrc: string; revokes: string[]; audio: HTMLAudioElement | null };
    }).__readAloudProbe;
    return {
      plays: state?.plays ?? 0,
      lastSrc: state?.lastSrc ?? '',
      paused: state?.audio ? state.audio.paused : null,
      revokes: state?.revokes ? [...state.revokes] : []
    };
  });
}

async function gateSpeechRequests(page: Page) {
  let release!: () => void;
  const gate = new Promise<void>(resolve => { release = resolve; });
  await page.route('**/api/v1/tts/speech', async route => {
    await gate;
    await route.continue();
  });
  return release;
}

test.beforeEach(async ({ request }) => {
  await mkdir(evidence, { recursive: true });
  expect((await request.post(mockProviderOrigin + '/__test/reset')).status()).toBe(204);
  await clearTtsSettings(request);
});

test.afterEach(async ({ request }) => {
  await clearTtsSettings(request);
});

test('Settings configures read aloud, a completed chat reply plays manually, and stop releases the audio', async ({ page, request, browserName }) => {
  test.setTimeout(120_000);
  let connection: ConnectionRecord | null = null;
  let conversationId = '';
  let releaseSpeech: (() => void) | null = null;
  try {
    connection = await createConnection(request);
    await installAudioProbe(page);
    await gotoSettings(page, 'general');

    const section = page.locator('section[aria-labelledby="read-aloud-title"]');
    await expect(section.getByRole('heading', { name: 'Read aloud', level: 2 })).toBeVisible();
    await expect(section).toContainText('Nothing plays automatically, including bot replies');
    await expect(section).toContainText('4,096 characters');
    await expect(section).toContainText('there is no browser speech fallback');

    await page.getByLabel('Read-aloud connection').selectOption(connection.id);
    const model = page.getByLabel('Read-aloud model');
    await model.fill('tts-model');
    await model.blur();
    const voice = page.getByLabel('Read-aloud voice');
    await voice.fill('fixture-voice');
    await voice.blur();

    const status = page.locator('#settings-row-read-aloud-status');
    await expect(status).toContainText('Configured');
    await expect(status).toContainText('Ready: Read aloud uses this connection, model and voice.');
    await expect.poll(async () => {
      const settings = await (await request.get('/api/v1/settings')).json() as {
        tts_connection_id?: string | null;
        tts_model?: string | null;
        tts_voice?: string | null;
      };
      return [settings.tts_connection_id, settings.tts_model, settings.tts_voice];
    }).toEqual([connection.id, 'tts-model', 'fixture-voice']);
    // Saving settings never calls the provider.
    expect(await (await request.get(mockProviderOrigin + '/__test/last-speech-request')).json()).toBeNull();
    await section.scrollIntoViewIfNeeded();
    const settingsShot = evidencePath(browserName, 'settings-read-aloud-configured.png');
    if (settingsShot) await section.screenshot({ path: settingsShot });

    await page.goto('/');
    await expect(page.locator('#message-draft')).toBeVisible();
    await chooseModel(page, connection.name, 'fixture-model');
    await page.locator('#message-draft').fill('Read this reply aloud.');
    await page.getByRole('button', { name: 'Send message', exact: true }).click();

    const assistant = page.locator('.message--assistant').filter({ hasText: 'streamed fixture' }).last();
    await expect(assistant).toBeVisible({ timeout: 30_000 });
    await expect(page.locator('.streaming-message')).toHaveCount(0);
    conversationId = new URL(page.url()).hash.split('/').filter(Boolean).pop() ?? '';

    let speechRequests = 0;
    page.on('request', req => { if (req.url().endsWith('/api/v1/tts/speech')) speechRequests += 1; });

    // A completed reply never speaks on its own.
    expect((await probe(page)).plays).toBe(0);
    expect(await (await request.get(mockProviderOrigin + '/__test/last-speech-request')).json()).toBeNull();

    const responsePromise = page.waitForResponse(r => r.url().endsWith('/api/v1/tts/speech') && r.request().method() === 'POST');
    const requestPromise = page.waitForRequest(r => r.url().endsWith('/api/v1/tts/speech') && r.method() === 'POST');
    releaseSpeech = await gateSpeechRequests(page);
    await assistant.getByRole('button', { name: 'Read aloud', exact: true }).click();

    // The active control is available while the request is still loading.
    await expect(assistant.getByRole('button', { name: 'Stop reading', exact: true })).toBeVisible();
    expect((await probe(page)).plays).toBe(0);
    const speechRequest = await requestPromise;
    expect(speechRequest.postDataJSON()).toEqual({ text: 'streamed fixture' });
    const sentText = (speechRequest.postDataJSON() as { text: string }).text;

    releaseSpeech();
    const response = await responsePromise;
    expect(response.status()).toBe(200);
    const responseHeaders = await response.allHeaders();
    expect(responseHeaders['content-type']).toContain('audio/wav');
    expect(responseHeaders['cache-control']).toBe('no-store');
    expect(responseHeaders['x-content-type-options']).toBe('nosniff');

    await expect.poll(async () => (await probe(page)).plays).toBe(1);
    await expect(assistant.getByRole('button', { name: 'Stop reading', exact: true })).toBeVisible();
    const playing = await probe(page);
    expect(playing.lastSrc.startsWith('blob:')).toBe(true);
    expect(playing.paused).toBe(false);
    const chatShot = evidencePath(browserName, 'chat-read-aloud-playing.png');
    if (chatShot) await assistant.screenshot({ path: chatShot });

    const providerSpeech = await (await request.get(mockProviderOrigin + '/__test/last-speech-request')).json() as {
      model?: string;
      voice?: string;
      input?: string;
      response_format?: string;
    };
    expect(providerSpeech.model).toBe('tts-model');
    expect(providerSpeech.voice).toBe('fixture-voice');
    expect(providerSpeech.response_format).toBe('mp3');
    expect(providerSpeech.input).toBe(sentText);

    await assistant.getByRole('button', { name: 'Stop reading', exact: true }).click();
    await expect(assistant.getByRole('button', { name: 'Read aloud', exact: true })).toBeVisible();
    await expect.poll(async () => (await probe(page)).paused).toBe(true);
    const stopped = await probe(page);
    expect(stopped.revokes).toContain(stopped.lastSrc);
    expect(speechRequests).toBe(1);
  } finally {
    releaseSpeech?.();
    await page.unroute('**/api/v1/tts/speech').catch(() => {});
    if (conversationId) await request.delete(`/api/v1/conversations/${conversationId}`, { headers: { Origin: origin } });
    if (connection) await request.delete(`/api/v1/connections/${connection.id}`, { headers: { Origin: origin } });
  }
});

test('a Space page reads its title and prose without code and stops when the page closes', async ({ page, request, browserName }) => {
  test.setTimeout(120_000);
  let connection: ConnectionRecord | null = null;
  let pageId = '';
  let releaseSpeech: (() => void) | null = null;
  try {
    connection = await createConnection(request);
    await configureTtsViaApi(request, connection.id);
    await installAudioProbe(page);

    const title = 'M005 lighthouse notes';
    const body = [
      '# Readable heading',
      '',
      'The keeper climbs the stairs before dawn.',
      '',
      '```js',
      "const secretCode = 'never spoken';",
      '```',
      '',
      '- polish the lamp',
      ''
    ].join('\n');
    const created = await request.post('/api/v1/pages', { headers, data: { title, body_md: body } });
    expect([200, 201]).toContain(created.status());
    const value = await created.json() as { id?: string; page?: { id: string } };
    pageId = (value.page?.id ?? value.id) ?? '';

    await page.goto('/#/space/pages/' + encodeURIComponent(pageId));
    await expect(page.getByRole('textbox', { name: 'Page title' })).toHaveValue(title);
    await expect(page.getByRole('heading', { name: 'Readable heading' })).toBeVisible();
    expect((await probe(page)).plays).toBe(0);
    expect(await (await request.get(mockProviderOrigin + '/__test/last-speech-request')).json()).toBeNull();

    const responsePromise = page.waitForResponse(r => r.url().endsWith('/api/v1/tts/speech') && r.request().method() === 'POST');
    releaseSpeech = await gateSpeechRequests(page);
    await page.getByRole('button', { name: 'More page actions' }).click();
    const readItem = page.getByRole('menuitem', { name: 'Read aloud', exact: true });
    await expect(readItem).toBeVisible();
    await readItem.click();
    await expect(page.getByRole('status').filter({ hasText: 'Preparing read-aloud…' })).toBeVisible();

    releaseSpeech();
    const response = await responsePromise;
    expect(response.status()).toBe(200);
    await expect(page.getByRole('status').filter({ hasText: 'Reading aloud…' })).toBeVisible();
    await expect.poll(async () => (await probe(page)).plays).toBe(1);
    const playing = await probe(page);
    expect(playing.lastSrc.startsWith('blob:')).toBe(true);
    expect(playing.paused).toBe(false);
    const spaceShot = evidencePath(browserName, 'space-read-aloud-playing.png');
    if (spaceShot) await page.screenshot({ path: spaceShot });

    const providerSpeech = await (await request.get(mockProviderOrigin + '/__test/last-speech-request')).json() as {
      model?: string;
      voice?: string;
      input?: string;
    };
    expect(providerSpeech.model).toBe('tts-model');
    expect(providerSpeech.voice).toBe('fixture-voice');
    const input = providerSpeech.input ?? '';
    expect(input).toContain(title);
    expect(input).toContain('Readable heading');
    expect(input).toContain('The keeper climbs the stairs before dawn.');
    expect(input).toContain('polish the lamp');
    expect(input).not.toContain('secretCode');
    expect(input).not.toContain('never spoken');
    expect(input).not.toContain('```');
    expect(input).not.toContain('#');

    await page.getByRole('button', { name: 'More page actions' }).click();
    const stopItem = page.getByRole('menuitem', { name: 'Stop reading', exact: true });
    await expect(stopItem).toBeVisible();
    await stopItem.click();
    await expect(page.getByRole('status').filter({ hasText: 'Reading aloud…' })).toHaveCount(0);
    await expect.poll(async () => (await probe(page)).paused).toBe(true);
    const stopped = await probe(page);
    expect(stopped.revokes).toContain(stopped.lastSrc);

    // A second playback stops and revokes its Blob URL when the page unmounts.
    await page.getByRole('button', { name: 'More page actions' }).click();
    await page.getByRole('menuitem', { name: 'Read aloud', exact: true }).click();
    await expect(page.getByRole('status').filter({ hasText: 'Reading aloud…' })).toBeVisible();
    await expect.poll(async () => (await probe(page)).plays).toBe(2);
    const secondSrc = (await probe(page)).lastSrc;
    await page.goto('/#/chat');
    await expect.poll(async () => (await probe(page)).paused).toBe(true);
    const afterLeave = await probe(page);
    expect(afterLeave.revokes).toContain(secondSrc);
  } finally {
    releaseSpeech?.();
    await page.unroute('**/api/v1/tts/speech').catch(() => {});
    if (pageId) await request.post(`/api/v1/pages/${encodeURIComponent(pageId)}/archive`, { headers });
    if (connection) await request.delete(`/api/v1/connections/${connection.id}`, { headers: { Origin: origin } });
  }
});

test('a bot reply never auto-speaks and plays only when the owner presses Read aloud', async ({ page, request, browserName }) => {
  test.setTimeout(120_000);
  let connection: ConnectionRecord | null = null;
  let botId = '';
  try {
    connection = await createConnection(request);
    await configureTtsViaApi(request, connection.id);
    await installAudioProbe(page);

    const createdBot = await request.post('/api/v1/bots', {
      headers,
      data: { name: `M005 read aloud bot ${Date.now()}` }
    });
    expect(createdBot.status()).toBe(201);
    const bot = await createdBot.json() as { id: string; conversation_id: string };
    botId = bot.id;

    await page.goto('/#/chat/' + encodeURIComponent(bot.conversation_id));
    await expect(page.locator('.chat-header')).toBeVisible();
    await chooseModel(page, connection.name, 'bot-model');
    await page.locator('#message-draft').fill('Hello bot, please reply.');
    await page.getByRole('button', { name: 'Send message', exact: true }).click();

    const assistant = page.locator('.message--assistant').last();
    await expect(assistant).toContainText('I will keep that in mind.', { timeout: 60_000 });
    await expect(page.locator('.streaming-message')).toHaveCount(0);
    await page.waitForTimeout(400);
    expect((await probe(page)).plays).toBe(0);
    expect(await (await request.get(mockProviderOrigin + '/__test/last-speech-request')).json()).toBeNull();

    const responsePromise = page.waitForResponse(r => r.url().endsWith('/api/v1/tts/speech') && r.request().method() === 'POST');
    await assistant.getByRole('button', { name: 'Read aloud', exact: true }).click();
    const response = await responsePromise;
    expect(response.status()).toBe(200);
    await expect(assistant.getByRole('button', { name: 'Stop reading', exact: true })).toBeVisible();
    await expect.poll(async () => (await probe(page)).plays).toBe(1);
    const botShot = evidencePath(browserName, 'bot-read-aloud-manual.png');
    if (botShot) await assistant.screenshot({ path: botShot });
    const providerSpeech = await (await request.get(mockProviderOrigin + '/__test/last-speech-request')).json() as { input?: string };
    expect(providerSpeech.input).toBe('Noted. I will keep that in mind.');

    await assistant.getByRole('button', { name: 'Stop reading', exact: true }).click();
    await expect(assistant.getByRole('button', { name: 'Read aloud', exact: true })).toBeVisible();
    await expect.poll(async () => (await probe(page)).paused).toBe(true);
  } finally {
    if (botId) await request.delete(`/api/v1/bots/${encodeURIComponent(botId)}`, { headers: { Origin: origin } });
    if (connection) await request.delete(`/api/v1/connections/${connection.id}`, { headers: { Origin: origin } });
  }
});
