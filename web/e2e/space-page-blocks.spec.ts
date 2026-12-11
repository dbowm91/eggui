import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/space/006/screenshots');

const FENCE = String.fromCharCode(96).repeat(3);

const chartSpec = JSON.stringify({
  version: 1,
  type: 'bar',
  title: 'Revenue by month',
  subtitle: 'FY 2026',
  data: { values: [{ month: 'Jan', revenue: 12 }, { month: 'Feb', revenue: 18 }] },
  x: { key: 'month' },
  series: [{ key: 'revenue', name: 'Revenue' }]
}, null, 2);

const blockBody = [
  '# Report',
  'Intro text.',
  '',
  FENCE + 'chart',
  chartSpec,
  FENCE,
  '',
  FENCE + 'prompt',
  'Summarise the report for the team.',
  FENCE,
  '',
  FENCE + 'ui',
  '{"surface":"demo"}',
  FENCE,
  '',
  '- [ ] First task',
  '- [ ] Second task'
].join('\n');

async function seedPage(request: APIRequestContext, title: string, body: string): Promise<string> {
  const response = await request.post('/api/v1/pages', { headers, data: { title, body_md: body } });
  expect([200, 201], await response.text()).toContain(response.status());
  const value = await response.json() as { id?: string; page?: { id: string } };
  const id = value.page?.id ?? value.id;
  expect(id).toBeTruthy();
  return id as string;
}

async function openPage(page: Page, id: string, width: number, height: number, body: string): Promise<void> {
  await page.setViewportSize({ width, height });
  await page.goto('/');
  await page.evaluate(() => localStorage.setItem('eggui.theme', 'light'));
  await page.goto('/#/space/pages/' + encodeURIComponent(id));
  await expect(page.getByRole('region', { name: 'Space' })).toBeVisible();
  await expect(page.getByRole('textbox', { name: 'Markdown editor' })).toHaveValue(body);
}

test('Space M006 renders a chart, a prompt card and a widget block in the page preview', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const id = await seedPage(request, 'M006 blocks fixture', blockBody);
  await openPage(page, id, 1440, 900, blockBody);

  await expect(page.locator('.page-chart .chart-title')).toHaveText('Revenue by month');
  await expect(page.locator('.page-chart .chart-subtitle')).toHaveText('FY 2026');
  await expect(page.locator('.page-prompt-card')).toBeVisible();
  await expect(page.getByText('Summarise the report for the team.')).toBeVisible();
  await expect(page.locator('.page-ui-block .code-language')).toHaveText('ui');
  await expect(page.locator('.page-ui-explanation')).toHaveText('Widgets need a chat to run.');

  // A checklist item that sits after the fences still addresses its own line.
  const firstLine = blockBody.split('\n').findIndex(line => line.startsWith('- [ ] First task'));
  const checkboxes = page.locator('input.page-task-item');
  await expect(checkboxes).toHaveCount(2);
  await expect(checkboxes.nth(0)).toHaveAttribute('data-task-line', String(firstLine));
  await expect(checkboxes.nth(1)).toHaveAttribute('data-task-line', String(firstLine + 1));

  await page.screenshot({ path: resolve(evidence, 'space-m006-blocks-1440.png'), fullPage: true });
});

test('Space M006 inserts a heading and a chart from the insert menu', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const body = '# Notes\nBody text.\n';
  const id = await seedPage(request, 'M006 insert fixture', body);
  await openPage(page, id, 1440, 900, body);
  const editor = page.getByRole('textbox', { name: 'Markdown editor' });
  await editor.evaluate((element: HTMLTextAreaElement) => element.setSelectionRange(element.value.length, element.value.length));

  await page.getByRole('button', { name: 'Insert', exact: true }).click();
  const menu = page.getByRole('menu', { name: 'Insert page content' });
  await expect(menu).toBeVisible();
  await menu.getByRole('menuitem', { name: 'Heading 2' }).click();
  await expect(editor).toHaveValue('# Notes\nBody text.\n## Untitled heading\n');
  await expect(page.getByRole('heading', { name: 'Untitled heading' })).toBeVisible();

  await page.getByRole('button', { name: 'Insert', exact: true }).click();
  await page.getByRole('menu', { name: 'Insert page content' }).getByRole('menuitem', { name: 'Chart' }).click();
  await expect(editor).toHaveValue(/```chart/);
  await expect(page.locator('.page-chart .chart-title')).toHaveText('Revenue by month');
  await expect(page.locator('.page-chart .chart-subtitle')).toContainText('Chart fields to edit');
  // Space M014: the document is the surface the owner reads, so the raw
  // HTML comment is checked where the page renders it.
  await expect(page.locator('.space-document')).not.toContainText('<!--');

  await page.screenshot({ path: resolve(evidence, 'space-m006-insert-1440.png'), fullPage: true });
});

test('Space M006 opens the page chat with the prompt text prefilled', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const id = await seedPage(request, 'M006 prompt fixture', blockBody);
  await openPage(page, id, 1440, 900, blockBody);

  await page.locator('.page-prompt-card').getByRole('button', { name: 'Chat about this' }).click();
  await expect(page).toHaveURL(/#\/chat\//);
  await expect(page.getByRole('textbox', { name: 'Message' })).toHaveValue('Summarise the report for the team.');
  await page.screenshot({ path: resolve(evidence, 'space-m006-prompt-chat-1440.png'), fullPage: false });
});
