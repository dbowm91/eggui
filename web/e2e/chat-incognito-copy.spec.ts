import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';

// Chat M026 browser gate: an incognito chat carries no disclaimer.
//
// Turning incognito on used to raise a toast at the top of the page that
// explained what incognito does in three lines. The Details panel carried
// the same explanation a second time and the toggle's tooltip a third.
// The toggle's own pressed state says all of it: incognito is on.

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/chat/026/screenshots');

type ConversationEntry = { id: string; title: string };

const explanation = /nothing is retrieved from memory|will not use or create memory|stays saved and searchable|memory is off for this chat|tools, attachments/i;

async function createConversation(request: APIRequestContext) {
  const created = await request.post('/api/v1/conversations', { headers, data: {} });
  expect(created.status()).toBe(201);
  return await created.json() as ConversationEntry;
}

// A notice can arrive a moment after the click, so the page is watched for
// one instead of being asked once.
async function watchForNotices(page: Page) {
  await page.evaluate(() => {
    const scope = window as unknown as { __sawNotice?: boolean; __noticeObserver?: MutationObserver };
    scope.__sawNotice = false;
    scope.__noticeObserver?.disconnect();
    const observer = new MutationObserver(() => {
      if (document.querySelector('.toast')) scope.__sawNotice = true;
    });
    observer.observe(document.body, { childList: true, subtree: true });
    scope.__noticeObserver = observer;
  });
}

async function noticeSeen(page: Page) {
  return await page.evaluate(() => {
    const scope = window as unknown as { __sawNotice?: boolean; __noticeObserver?: MutationObserver };
    scope.__noticeObserver?.disconnect();
    return Boolean(scope.__sawNotice);
  });
}

test('turning incognito on raises no notice over the page', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });

  for (const width of [1440, 390]) {
    // A chat of its own, so the second width does not find incognito
    // already turned on by the first one.
    const conversation = await createConversation(request);
    await page.setViewportSize({ width, height: width === 390 ? 844 : 1000 });
    await page.goto('/#/chat/' + conversation.id);
    const toggle = page.getByRole('button', { name: 'Incognito', exact: true });
    await expect(toggle).toBeVisible();
    const off = await toggle.evaluate(element => getComputedStyle(element).backgroundColor);

    await watchForNotices(page);
    await toggle.click();
    await expect(toggle).toHaveAttribute('aria-pressed', 'true');

    // The notice, if there is one, arrives right after the click.
    await page.waitForTimeout(2500);
    expect(await noticeSeen(page), 'no notice may rise over the page at ' + width + 'px').toBe(false);
    await expect(page.locator('.toast')).toHaveCount(0);

    // And the chat surface explains nothing about incognito.
    const surface = await page.locator('.chat-workspace').innerText();
    expect(surface, 'the chat must not explain incognito at ' + width + 'px').not.toMatch(explanation);

    // The toggle carries the state on its own.
    const on = await toggle.evaluate(element => getComputedStyle(element).backgroundColor);
    expect(on, 'the toggle must show that incognito is on at ' + width + 'px').not.toBe(off);

    await page.screenshot({ path: resolve(evidence, 'incognito-' + width + '.png'), fullPage: false });
  }
});

test('a chat that is already incognito opens without a notice', async ({ page, request }) => {
  const conversation = await createConversation(request);
  const patched = await request.patch('/api/v1/conversations/' + conversation.id, {
    headers,
    data: { memory_enabled: false }
  });
  expect(patched.status()).toBe(200);

  await page.setViewportSize({ width: 390, height: 844 });
  await watchForNotices(page);
  await page.goto('/#/chat/' + conversation.id);
  const toggle = page.getByRole('button', { name: 'Incognito', exact: true });
  await expect(toggle).toHaveAttribute('aria-pressed', 'true');
  await page.waitForTimeout(1500);
  expect(await noticeSeen(page), 'an incognito chat must open without a notice').toBe(false);
  const surface = await page.locator('.chat-workspace').innerText();
  expect(surface).not.toMatch(explanation);
});

test('the Details panel states the memory mode without explaining it', async ({ page, request }) => {
  const conversation = await createConversation(request);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/#/chat/' + conversation.id);
  const toggle = page.getByRole('button', { name: 'Incognito', exact: true });
  if ((await toggle.getAttribute('aria-pressed')) !== 'true') {
    await toggle.click();
    await expect(toggle).toHaveAttribute('aria-pressed', 'true');
  }

  await page.getByRole('button', { name: 'Details' }).click();
  const panel = page.locator('.context-panel');
  await expect(panel).toBeVisible();
  await expect(panel).toContainText('Off (incognito)');
  expect(await panel.innerText(), 'the panel must not explain incognito').not.toMatch(explanation);
});
