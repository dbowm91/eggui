import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';

// The browser gate checks that the page is a document, not a split editor.
//
// The owner asked for an editor for people who do not know Markdown: no source
// pane, no Markdown on screen, one centred document column, and the page
// details closed until they are asked for. The gate measures each of those in
// the running build and writes the evidence against the reference images.

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/space/014/screenshots');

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
  expect([200, 201], await created.text()).toContain(created.status());
  const value = await created.json() as { id?: string; page?: { id: string } };
  return (value.page?.id ?? value.id) as string;
}

async function readBody(request: APIRequestContext, id: string): Promise<string> {
  const response = await request.get('/api/v1/pages/' + encodeURIComponent(id), { headers });
  expect(response.status(), await response.text()).toBe(200);
  const value = await response.json() as { body_md?: string; page?: { body_md: string } };
  return (value.page?.body_md ?? value.body_md) as string;
}

/** The computed style a selector resolves to on the running page. */
async function styleOf(page: Page, selector: string, property: string): Promise<string> {
  return page.locator(selector).first().evaluate(
    (element, name) => getComputedStyle(element).getPropertyValue(name),
    property
  );
}

test.beforeAll(async () => {
  await mkdir(evidence, { recursive: true });
});

test('Space M014 reads the page as a document and never as Markdown', async ({ page, request }) => {
  test.setTimeout(120_000);
  const run = Date.now().toString(36);
  const title = 'M014 document ' + run;
  const id = await seedPage(request, title, BODY);
  const mirror = page.getByRole('textbox', { name: 'Markdown editor' });

  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/#/space/pages/' + encodeURIComponent(id));
  await expect(page.getByRole('heading', { name: 'A page the owner reads' })).toBeVisible();

  // The stored body is still Markdown, but it is the storage rather than a
  // surface: the mirror is transparent, out of the tab order, and off screen.
  await expect(mirror).toHaveCount(1);
  expect(await styleOf(page, '.space-editor-mirror', 'opacity'), 'the mirror is invisible').toBe('0');
  expect(await mirror.getAttribute('tabindex'), 'the mirror is out of the tab order').toBe('-1');

  // The formatted document is what the owner reads: a heading, bold text, list
  // items with real markers, checkboxes and a quote.
  await expect(page.locator('.space-document h1')).toHaveText('A page the owner reads');
  await expect(page.locator('.space-document strong').first()).toHaveText('owner');
  await expect(page.locator('.space-document .page-block-marker')).toHaveCount(2);
  await expect(page.locator('.space-document input.page-task-item')).toHaveCount(2);
  await expect(page.locator('.space-document blockquote')).toHaveCount(1);
  const visibleDocumentFields = page.locator('.space-document textarea:visible');
  await expect(visibleDocumentFields).toHaveCount(1);
  await expect(visibleDocumentFields).toHaveAttribute('aria-label', 'Page title');

  // No source pane and no preview pane survive beside the document.
  await expect(page.locator('.space-editor-source, .space-editor-preview')).toHaveCount(0);
  await expect(page.locator('.space-document')).toHaveCount(1);

  // The title is the document's own first line rather than a label in the
  // chrome above it, and the formatting controls sit on the page, so the
  // owner formats words instead of typing Markdown.
  const titleField = page.getByRole('textbox', { name: 'Page title' });
  await expect(titleField).toHaveValue(title);
  expect(
    await titleField.evaluate(element => element.closest('.space-document') !== null),
    'the title is the first line of the document'
  ).toBe(true);
  const formatBar = page.getByRole('group', { name: 'Formatting' });
  for (const control of ['Bold', 'Italic', 'Code', 'Link']) {
    await expect(formatBar.getByRole('button', { name: control })).toBeVisible();
  }

  // The document is one centred column, not a split editor.
  const width = await page.locator('.space-document > .page-section-preview').first().evaluate(
    element => element.getBoundingClientRect().width
  );
  expect(width, 'the document column').toBeLessThanOrEqual(42 * 16);
  expect(width, 'the document column').toBeGreaterThan(30 * 16);

  // The page details stay closed until the owner asks for them.
  await expect(page.locator('.space-details')).toHaveCount(0);
  await page.screenshot({ path: resolve(evidence, 'm014-document-1440.png'), fullPage: false });

  await page.getByRole('button', { name: 'Details', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Page details' })).toBeVisible();
  await page.screenshot({ path: resolve(evidence, 'm014-details-1440.png'), fullPage: false });
  await page.getByRole('button', { name: 'Close', exact: true }).click();
  await expect(page.locator('.space-details')).toHaveCount(0);

  await page.setViewportSize({ width: 390, height: 844 });
  await page.screenshot({ path: resolve(evidence, 'm014-document-390.png'), fullPage: false });
  const phoneWidth = await page.locator('.space-document > .page-section-preview').first().evaluate(
    element => element.getBoundingClientRect().width
  );
  expect(phoneWidth, 'the phone column fits the screen').toBeLessThanOrEqual(390);
});

test('Space M014 writes into the document and stores Markdown behind it', async ({ page, request }) => {
  test.setTimeout(120_000);
  const run = Date.now().toString(36);
  const id = await seedPage(request, 'M014 writing ' + run, '# Plan\n\nA paragraph.\n');

  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/#/space/pages/' + encodeURIComponent(id));

  // The owner types straight into the paragraph, with no Markdown in sight.
  const paragraph = page.getByRole('textbox', { name: 'A paragraph.' });
  await paragraph.click();
  await page.keyboard.press('End');
  await page.keyboard.type(' More words.');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await expect
    .poll(() => readBody(request, id), { timeout: 20_000 })
    .toContain('A paragraph. More words.');

  // Enter starts a new paragraph, separated by the blank line a paragraph
  // needs, and the owner keeps writing in it.
  await paragraph.click();
  await page.keyboard.press('End');
  await page.keyboard.press('Enter');
  await page.keyboard.type('A second paragraph.');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await expect
    .poll(() => readBody(request, id), { timeout: 20_000 })
    .toContain('A paragraph. More words.\n\nA second paragraph.');

  // The type menu turns a paragraph into a heading without Markdown either.
  await page.getByRole('button', { name: 'Change the type of A second paragraph.' }).click();
  await page.getByRole('menuitem', { name: 'Heading 2', exact: true }).click();
  await expect(page.locator('.space-document h2.page-section-heading')).toHaveText('A second paragraph.');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await expect
    .poll(() => readBody(request, id), { timeout: 20_000 })
    .toContain('## A second paragraph.');

  // The insert menu writes at the owner's caret, so a checklist lands after
  // the paragraph the owner is in rather than at the top of the page, and the
  // stored body keeps its Markdown task markers.
  await page.getByRole('button', { name: 'Insert', exact: true }).click();
  await page.getByRole('menuitem', { name: 'Checklist', exact: true }).click();
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await expect
    .poll(() => readBody(request, id), { timeout: 20_000 })
    .toContain('- [ ]');
  const written = await readBody(request, id);
  expect(written.indexOf('- [ ]'), 'the checklist follows the paragraph').toBeGreaterThan(
    written.indexOf('A second paragraph.')
  );

  await page.screenshot({ path: resolve(evidence, 'm014-writing-1440.png'), fullPage: false });
});

test('Space M014 draws a block once and formats the words the owner selects', async ({ page, request }) => {
  test.setTimeout(120_000);
  const run = Date.now().toString(36);
  const body = ['# Plan', '', 'A paragraph.', '', '## Notes', '', 'A note paragraph.', ''].join('\n');
  const id = await seedPage(request, 'M014 sections ' + run, body);

  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/#/space/pages/' + encodeURIComponent(id));

  // A heading starts a section, and each section draws its own text: the page
  // shows every block once instead of repeating the body under each heading.
  const paragraphs = page.locator('.space-document .page-block-text');
  await expect(paragraphs).toHaveCount(2);
  await expect(paragraphs.nth(0)).toHaveText('A paragraph.');
  await expect(paragraphs.nth(1)).toHaveText('A note paragraph.');
  await page.screenshot({ path: resolve(evidence, 'm014-sections-1440.png'), fullPage: false });

  // Bold is a control on the page, and the Markdown is what the page stores
  // behind it: the owner never types the asterisks.
  const paragraph = page.getByRole('textbox', { name: 'A paragraph.' });
  await paragraph.click();
  await page.keyboard.press('Home');
  await page.keyboard.press('Shift+End');
  await page.getByRole('button', { name: 'Bold', exact: true }).click();
  await expect(page.locator('.space-document strong').first()).toHaveText('A paragraph.');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await expect
    .poll(() => readBody(request, id), { timeout: 20_000 })
    .toContain('**A paragraph.**');

  // The words stay formatted in the document, and the Markdown keeps them.
  await expect(page.locator('.space-document strong').first()).toHaveText('A paragraph.');
  await page.screenshot({ path: resolve(evidence, 'm014-formatting-1440.png'), fullPage: false });

  // The block surface and the controls that format it pass the house scan.
  const accessibility = await new AxeBuilder({ page }).include('.space-page').analyze();
  const violations = accessibility.violations.flatMap(violation =>
    violation.nodes.map(node => ({ id: violation.id, target: node.target, failure: node.failureSummary }))
  );
  expect(violations, JSON.stringify(violations)).toEqual([]);
});
