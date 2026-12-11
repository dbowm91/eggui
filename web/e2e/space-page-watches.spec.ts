import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/space/009/screenshots');

type Bot = { id: string; name: string };
type PageWatch = { page_id: string; bot_id: string; bot_name: string; enabled: boolean };

async function openDetails(page: Page): Promise<void> {
  if (await page.locator('.space-details').count() > 0) return;
  await page.getByRole('button', { name: 'Details', exact: true }).click();
  await expect(page.locator('.space-details')).toBeVisible();
}

async function seedPage(request: APIRequestContext, title: string, body: string): Promise<string> {
  const response = await request.post('/api/v1/pages', { headers, data: { title, body_md: body } });
  expect([200, 201], await response.text()).toContain(response.status());
  const value = await response.json() as { id?: string; page?: { id: string } };
  const id = value.page?.id ?? value.id;
  expect(id).toBeTruthy();
  return id as string;
}

async function openPage(page: Page, id: string, width: number, height: number): Promise<void> {
  await page.setViewportSize({ width, height });
  await page.goto('/');
  await page.evaluate(() => localStorage.setItem('eggui.theme', 'light'));
  await page.goto('/#/space/pages/' + encodeURIComponent(id));
  await expect(page.getByRole('region', { name: 'Space' })).toBeVisible();
  await expect(page.getByRole('textbox', { name: 'Markdown editor' })).toHaveValue('# Watched\nBody.\n');
}

test('Space M009 turns a bot watch on and off from the page details', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const created = await request.post('/api/v1/bots', { headers, data: { name: 'M009 watcher' } });
  expect(created.status(), await created.text()).toBe(201);
  const bot = await created.json() as Bot;

  try {
    const id = await seedPage(request, 'M009 watch fixture', '# Watched\nBody.\n');
    await openPage(page, id, 1440, 900);
    await openDetails(page);

    const panel = page.getByRole('region', { name: 'Notify bots' });
    await expect(panel).toBeVisible();
    await expect(panel.getByText('Each bot follows its own instructions; page text does not decide what it does.')).toBeVisible();

    const row = panel.locator('.page-watch-row').filter({ hasText: bot.name });
    await expect(row).toBeVisible();
    const toggle = row.getByRole('checkbox', { name: 'Notify ' + bot.name + ' on this page' });
    await expect(toggle).not.toBeChecked();

    const enabled = page.waitForResponse(response =>
      response.request().method() === 'PUT' && response.url().endsWith('/api/v1/pages/' + encodeURIComponent(id) + '/watches/' + encodeURIComponent(bot.id))
    );
    await toggle.click();
    expect((await enabled).status()).toBe(204);
    await expect(toggle).toBeChecked();

    const watches = await (await request.get('/api/v1/pages/' + encodeURIComponent(id) + '/watches', { headers: { Origin: origin } })).json() as PageWatch[];
    const saved = watches.find(watch => watch.bot_id === bot.id);
    expect(saved?.enabled).toBe(true);

    await page.screenshot({ path: resolve(evidence, 'space-m009-notify-bots-1440.png'), fullPage: true });

    const disabled = page.waitForResponse(response =>
      response.request().method() === 'PUT' && response.url().endsWith('/api/v1/pages/' + encodeURIComponent(id) + '/watches/' + encodeURIComponent(bot.id))
    );
    await toggle.click();
    expect((await disabled).status()).toBe(204);
    await expect(toggle).not.toBeChecked();
    const after = await (await request.get('/api/v1/pages/' + encodeURIComponent(id) + '/watches', { headers: { Origin: origin } })).json() as PageWatch[];
    expect(after.find(watch => watch.bot_id === bot.id)?.enabled).toBe(false);
  } finally {
    await request.delete('/api/v1/bots/' + encodeURIComponent(bot.id), { headers: { Origin: origin } });
  }
});
