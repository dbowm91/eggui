import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Locator, type Page } from '@playwright/test';
import { mockProviderUrl } from './test-config';

// Chat M023 browser gate: the styling defects a phone reveals.
//
// 1. The assistant action row carries one labelled action, "Save as page",
//    beside three icon-only ones. The row's own rule gave every button a
//    28-pixel square, so the labelled button was narrower than its own
//    content: the glyph was squeezed to zero width, painted over the label,
//    and the tail of the label was not clickable.
// 2. The Space page laid its tree out as a 112-pixel rail beside the editor
//    on a phone, so every page title was cut off mid-word.
//
// Both gates assert measured geometry, so they fail against the old rules
// and pass against the new ones.

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/chat/023/screenshots');

type ConversationEntry = { id: string; title: string };

type ActionGeometry = {
  buttonRight: number;
  svgRight: number;
  textLeft: number;
  textRight: number;
  scrollWidth: number;
  clientWidth: number;
};

async function createConnection(request: APIRequestContext) {
  const created = await request.post('/api/v1/connections', {
    headers,
    data: { name: `M023 mock ${Date.now()}`, base_url: mockProviderUrl }
  });
  expect(created.status()).toBe(201);
  return await created.json() as { id: string; name: string };
}

async function createConversation(request: APIRequestContext) {
  const created = await request.post('/api/v1/conversations', { headers, data: {} });
  expect(created.status()).toBe(201);
  return await created.json() as ConversationEntry;
}

async function chooseModel(page: Page, connectionName: string, modelId: string) {
  await page.locator('.model-picker-trigger').click();
  await expect(page.locator('.model-picker-content')).toBeVisible();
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

async function actionGeometry(button: Locator): Promise<ActionGeometry> {
  return await button.evaluate((element) => {
    const svg = element.querySelector('svg');
    const svgBox = svg ? svg.getBoundingClientRect() : null;
    const buttonBox = element.getBoundingClientRect();
    const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
    let textBox: DOMRect | null = null;
    while (walker.nextNode()) {
      const node = walker.currentNode;
      if (node.textContent && node.textContent.trim()) {
        const range = document.createRange();
        range.selectNodeContents(node);
        textBox = range.getBoundingClientRect();
        break;
      }
    }
    return {
      buttonRight: buttonBox.right,
      svgRight: svgBox ? svgBox.right : Number.NaN,
      textLeft: textBox ? textBox.left : Number.NaN,
      textRight: textBox ? textBox.right : Number.NaN,
      scrollWidth: element.scrollWidth,
      clientWidth: element.clientWidth
    };
  });
}

test('the labelled action keeps its glyph and its label apart', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const connection = await createConnection(request);
  const conversation = await createConversation(request);

  await page.goto(`/#/chat/${conversation.id}`);
  await chooseModel(page, connection.name, 'bot-model');
  await page.locator('#message-draft').fill('Measure the assistant action row.');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();

  const assistant = page.locator('.message--assistant').last();
  await expect(assistant).toBeVisible({ timeout: 30_000 });
  const save = assistant.getByRole('button', { name: 'Save as page' });
  await expect(save).toBeVisible();

  for (const width of [1440, 390]) {
    await page.setViewportSize({ width, height: width === 390 ? 844 : 1000 });
    await save.scrollIntoViewIfNeeded();
    const geometry = await actionGeometry(save);

    // The glyph stops where the label begins.
    expect(geometry.svgRight, `the glyph must not reach into the label at ${width}px`).toBeLessThanOrEqual(geometry.textLeft);
    // The label fits inside the button.
    expect(geometry.textRight, `the label must fit the button at ${width}px`).toBeLessThanOrEqual(geometry.buttonRight + 1);
    // The button is not narrower than its own content.
    expect(geometry.scrollWidth, `the button must not overflow its content at ${width}px`).toBeLessThanOrEqual(geometry.clientWidth + 1);

    await assistant.locator('.message-actions').screenshot({ path: resolve(evidence, `action-row-${width}.png`) });
  }
});

test('the Space tree is not squeezed into a rail on a phone', async ({ page }) => {
  await mkdir(evidence, { recursive: true });
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/#/space/pages');
  await expect(page.getByRole('region', { name: 'Page tree' })).toBeVisible();

  await page.getByRole('button', { name: 'New page', exact: true }).click();
  const title = 'A mobile page with a long title ' + Date.now().toString(36);
  await page.getByRole('textbox', { name: 'Page title' }).fill(title);
  await page.locator('.space-editor-save').getByRole('button', { name: 'Save', exact: true }).click();
  await expect(page.getByText('Saved', { exact: true })).toBeVisible();

  const item = page.locator('.space-tree-item').filter({ hasText: title }).first();
  await expect(item).toBeVisible();
  const clipped = await item.locator('.space-tree-title').evaluate(element => element.scrollWidth > element.clientWidth + 1);
  expect(clipped, 'the page title must not be cut off in the tree at 390px').toBe(false);

  const rail = await page.locator('.space-tree-panel').boundingBox();
  const editor = await page.locator('.space-editor').boundingBox();
  expect(rail, 'the page tree must be laid out').not.toBeNull();
  expect(editor, 'the page editor must be laid out').not.toBeNull();
  // The tree stacks above the editor instead of sharing the width with it.
  expect(editor!.y, 'the editor must sit below the tree at 390px').toBeGreaterThanOrEqual(rail!.y + rail!.height - 1);
  expect(rail!.width, 'the tree must use the phone width, not a narrow rail').toBeGreaterThan(300);

  // Capture from the top of the tree, so the frame shows the tree using
  // the phone width rather than a scrolled view of it.
  await page.evaluate(() => {
    for (const el of Array.from(document.querySelectorAll('*'))) {
      if (el.scrollTop) el.scrollTop = 0;
    }
    window.scrollTo(0, 0);
  });
  await page.waitForTimeout(500);
  await page.screenshot({ path: resolve(evidence, 'space-tree-390.png'), fullPage: false });
});

test('the Work items header link meets the AA minimum target size', async ({ page }) => {
  await mkdir(evidence, { recursive: true });
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/#/tasks');
  const link = page.getByRole('link', { name: 'Open owner attention queue' });
  await expect(link).toBeVisible();
  const box = await link.boundingBox();
  expect(box, 'the header link must be laid out').not.toBeNull();
  // The link sits beside the heading rather than inside a sentence, so the
  // inline exception does not apply to it.
  expect(box!.height, 'the header link must meet the 24-pixel AA minimum height').toBeGreaterThanOrEqual(24);

  await page.screenshot({ path: resolve(evidence, 'tasks-link-390.png'), fullPage: false });
});
