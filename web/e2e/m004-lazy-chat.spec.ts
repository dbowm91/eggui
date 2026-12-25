import { expect, test } from '@playwright/test';

for (const mode of ['abort', 'http-503'] as const) {
  test(`failed ChatWorkspace chunk fetch (${mode}) shows an error and retry loads the chat`, async ({ page }) => {
    let blocked = true;
    await page.route(/\/assets\/ChatWorkspace-[^/]+\.js(?:\?.*)?$/, route => {
      if (!blocked) return route.continue();
      return mode === 'abort' ? route.abort() : route.fulfill({ status: 503, body: 'unavailable' });
    });
    await page.goto('/#/chat');
    await expect(page.getByRole('heading', { name: 'This page could not be loaded' })).toBeVisible();
    await expect(page.getByRole('button', { name: 'Retry page load' })).toBeVisible();
    await expect(page.locator('.chat-workspace')).toHaveCount(0);

    blocked = false;
    await page.getByRole('button', { name: 'Retry page load' }).click();
    await expect(page.getByRole('region', { name: 'Chat workspace' })).toBeVisible({ timeout: 15_000 });
    await expect(page.locator('.route-load-error')).toHaveCount(0);
  });
}

test('a non-chat entry does not eagerly request the ChatWorkspace chunk', async ({ page }) => {
  const chatChunkRequests: string[] = [];
  page.on('request', request => {
    if (/\/assets\/ChatWorkspace-[^/]+\.js(?:\?.*)?$/.test(request.url())) chatChunkRequests.push(request.url());
  });
  await page.goto('/#/settings');
  await expect(page).toHaveTitle('Settings · EggUI');
  await expect(page.locator('.routed-page-host')).toBeVisible();
  await expect(page.locator('.route-loading')).toHaveCount(0);
  await expect(page.locator('.route-load-error')).toHaveCount(0);
  expect(chatChunkRequests).toEqual([]);
});
