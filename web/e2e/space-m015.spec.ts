import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';

// The page reads like the reference and the phone
// reads like a page.
//
// The owner asked on 2026-12-11 for the look to be refined against the
// reference images and for the mobile view to be cleaned up, naming the
// checkmarks, which were painted 44 pixels wide by the native checkbox.
//
// The gate measures each of those in the running build and writes the
// evidence against the reference images.

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/space/015/screenshots');

const BODY = [
  '# A page the owner reads',
  '',
  'The **owner** writes here, and the page shows it formatted.',
  '',
  '- one item',
  '- another item',
  '',
  '- [x] a finished task',
  '- [ ] an open task',
  '',
  '> One quoted line.',
  ''
].join('\n');

async function seedPage(request: APIRequestContext, title: string, body: string): Promise<string> {
  const created = await request.post('/api/v1/pages', { headers, data: { title, body_md: body } });
  const value = await created.json() as { id?: string; page?: { id: string } };
  return (value.page?.id ?? value.id) as string;
}

/** The computed style a selector resolves to on the running page. */
async function styleOf(page: Page, selector: string, property: string): Promise<string> {
  return page.locator(selector).first().evaluate(
    (element, name) => getComputedStyle(element).getPropertyValue(name),
    property
  );
}

async function openPage(page: Page, id: string, width: number, height: number): Promise<void> {
  await page.setViewportSize({ width, height });
  await page.goto('/#/space/pages/' + encodeURIComponent(id));
  await expect(page.locator('.space-document')).toBeVisible();
}

test.beforeAll(async () => {
  await mkdir(evidence, { recursive: true });
});

test('Space M015 paints a small checkmark inside the phone target', async ({ page, request }) => {
  test.setTimeout(120_000);
  const id = await seedPage(request, 'M015 checklist ' + Date.now().toString(36), BODY);
  await openPage(page, id, 390, 844);

  // The open task, not the finished one.
  const toggle = page.getByRole('checkbox', { name: 'an open task' });
  const target = await toggle.boundingBox();
  expect(target, 'the phone checklist target is laid out').not.toBeNull();
  // The house rule: the target is at least 44 pixels, so a thumb finds it.
  expect(target!.width, 'the phone checklist target is at least 44 CSS pixels').toBeGreaterThanOrEqual(44);
  expect(target!.height, 'the phone checklist target is at least 44 CSS pixels').toBeGreaterThanOrEqual(44);

  // The ink is the mark, and the mark is small: the owner sees a box, not a
  // 44 pixel tick.
  const mark = await page.getByRole('checkbox', { name: 'an open task' })
    .locator('xpath=..')
    .locator('.page-task-mark')
    .boundingBox();
  expect(mark, 'the checkmark is painted').not.toBeNull();
  expect(mark!.width, 'the painted checkmark is small').toBeLessThanOrEqual(22);
  expect(mark!.height, 'the painted checkmark is small').toBeLessThanOrEqual(22);

  // The mark sits on the first line of the task, not in the middle of the
  // target, so it reads as the box of that line.
  const lined = await page.getByRole('checkbox', { name: 'an open task' })
    .locator('xpath=..')
    .evaluate(element => {
    const mark = element.querySelector('.page-task-mark');
    if (!mark) return null;
    const box = mark.getBoundingClientRect();
    const target = element.getBoundingClientRect();
    return { offset: Math.round(box.top - target.top), size: Math.round(box.height) };
  });
  expect(lined, 'the mark is inside the target').not.toBeNull();
  expect(lined!.offset, 'the mark sits near the top of the target').toBeLessThanOrEqual(8);

  // The checked mark is painted too, and the check is the accent, not the
  // native tick.
  await expect(toggle).not.toBeChecked();
  await toggle.click();
  await expect(toggle).toBeChecked();
  const painted = await styleOf(page, '.page-task-mark', 'background-color');
  expect(painted, 'the checked mark is painted').not.toBe('rgba(0, 0, 0, 0)');

  await page.screenshot({ path: resolve(evidence, 'm015-checklist-390.png'), fullPage: false });
});

test('Space M015 gives a phone block no room for controls nobody can see', async ({ page, request }) => {
  test.setTimeout(120_000);
  const id = await seedPage(request, 'M015 blocks ' + Date.now().toString(36), BODY);
  await openPage(page, id, 390, 844);

  // The controls sit in the gutter beside the text, so they cannot take a
  // row of their own.
  expect(
    await styleOf(page, '.page-block-controls', 'position'),
    'the phone block controls are out of the flow'
  ).toBe('absolute');

  const reserved = await page.evaluate(() => {
    let worst = 0;
    for (const block of Array.from(document.querySelectorAll('.page-block'))) {
      if (block.querySelector('.page-block-checklist')) continue;
      const text = block.querySelector('.page-block-text');
      if (!text) continue;
      // The empty row the controls used to take was above the text.
      const gap = text.getBoundingClientRect().top - block.getBoundingClientRect().top;
      if (gap > worst) worst = gap;
    }
    return Math.round(worst);
  });
  expect(reserved, 'a block carries no empty row for its controls').toBeLessThanOrEqual(4);

  // The controls are still reachable with a thumb: the owner taps into a
  // block and the controls come with it.
  const paragraph = page.getByRole('textbox', { name: 'The owner writes here, and the page shows it formatted.' });
  await paragraph.click();
  await expect
    .poll(async () => await styleOf(page, '.page-block-controls', 'opacity'))
    .toBe('1');
  await page.getByRole('button', { name: 'Change the type of The owner writes here, and the page shows it formatted.' }).click();
  await expect(page.getByRole('menuitem', { name: 'Heading 2', exact: true })).toBeVisible();

  await page.screenshot({ path: resolve(evidence, 'm015-blocks-390.png'), fullPage: false });
});

test('Space M015 keeps the phone chrome short and the page in view', async ({ page, request }) => {
  test.setTimeout(120_000);
  const id = await seedPage(request, 'M015 chrome ' + Date.now().toString(36), BODY);
  await openPage(page, id, 390, 844);

  // The M030 phone editor head is two rows: the format bar and its own save
  // row. It stays short and the save controls sit below the format bar.
  const head = await page.locator('.space-editor-head').boundingBox();
  expect(head, 'the editor head is laid out').not.toBeNull();
  expect(head!.height, 'the editor head is two rows on a phone').toBeLessThanOrEqual(96);
  const formatBar = await page.locator('.page-format-bar').boundingBox();
  const saveControls = await page.locator('.space-editor-save').boundingBox();
  expect(formatBar, 'the format bar is laid out').not.toBeNull();
  expect(saveControls, 'the save controls are laid out').not.toBeNull();
  expect(saveControls!.y, 'the save controls sit on their own row below the format bar')
    .toBeGreaterThanOrEqual(formatBar!.y + formatBar!.height - 1);
  expect(saveControls!.x, 'the save controls stay on the phone').toBeGreaterThanOrEqual(0);
  expect(saveControls!.x + saveControls!.width, 'the save controls stay on the phone').toBeLessThanOrEqual(390);
  expect(saveControls!.y + saveControls!.height, 'the save controls stay within the editor head')
    .toBeLessThanOrEqual(head!.y + head!.height + 1);

  // The document starts near the top of the screen instead of under a
  // stack of workspace chrome.
  const document = await page.locator('.space-document').boundingBox();
  expect(document, 'the document is laid out').not.toBeNull();
  expect(document!.y, 'the page starts near the top of a phone').toBeLessThanOrEqual(260);

  // And the page the owner opened is on the screen.
  const editor = await page.locator('.space-editor').boundingBox();
  expect(editor!.y + editor!.height, 'the page fits the first viewport on a phone').toBeLessThanOrEqual(844);

  // The workspace chrome steps aside for the page.
  await expect(page.locator('.space-eyebrow')).toBeHidden();
  await expect(page.locator('.space-refresh-summary')).toBeHidden();

  const accessibility = await new AxeBuilder({ page }).include('.space-page').analyze();
  const violations = accessibility.violations.flatMap(violation =>
    violation.nodes.map(node => ({ id: violation.id, target: node.target, failure: node.failureSummary }))
  );
  expect(violations, JSON.stringify(violations)).toEqual([]);

  await page.screenshot({ path: resolve(evidence, 'm015-document-390.png'), fullPage: false });
});

test('Space M015 sets the document in the reference scale', async ({ page, request }) => {
  test.setTimeout(120_000);
  const id = await seedPage(request, 'M015 scale ' + Date.now().toString(36), BODY);
  await openPage(page, id, 1440, 900);

  // The title is the page: it is the biggest thing on it.
  const title = await page.locator('.space-document-title').evaluate(
    element => parseFloat(getComputedStyle(element).fontSize)
  );
  // The reading scale keeps the title prominent, and the
  // relation between the title, the heading and the body still holds.
  expect(title, 'the document title is a title').toBeGreaterThanOrEqual(24);

  // A section heading is a step below the title and the body is a step
  // below that.
  const heading = await page.locator('.space-document h1.page-section-heading').evaluate(
    element => parseFloat(getComputedStyle(element).fontSize)
  );
  const body = await page.locator('.space-document .page-block-text').first().evaluate(
    element => parseFloat(getComputedStyle(element).fontSize)
  );
  expect(heading, 'a section heading is below the title').toBeLessThan(title);
  expect(heading, 'a section heading is above the body').toBeGreaterThan(body);

  // The document is one centred column, not a page that runs to the edge.
  const column = await page.locator('.space-document > .page-section-preview').first().evaluate(
    element => element.getBoundingClientRect().width
  );
  expect(column, 'the document column').toBeLessThanOrEqual(42 * 16);
  expect(column, 'the document column').toBeGreaterThan(30 * 16);

  // The tree settles after its own list request, so the evidence waits for
  // it rather than catching the panel empty beside an open page.
  await expect(page.locator('.space-tree-panel [role="treeitem"]').first()).toBeVisible();
  await page.screenshot({ path: resolve(evidence, 'm015-document-1440.png'), fullPage: false });
});
