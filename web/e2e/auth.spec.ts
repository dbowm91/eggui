import { expect, test } from '@playwright/test';
import { ADMIN_PASSWORD, ADMIN_USERNAME, origin } from './auth';

const headers = { Origin: origin(), 'Content-Type': 'application/json' };

test('a protected route answers unauthenticated without a session', async ({ browser }) => {
  // The configuration storage state signs the shared fixtures in, so the
  // signed-out check needs a context of its own.
  const context = await browser.newContext({
    baseURL: origin(),
    storageState: { cookies: [], origins: [] }
  });
  const response = await context.request.get('/api/v1/conversations');
  expect(response.status()).toBe(401);
  const body = (await response.json()) as { code: string };
  expect(body.code).toBe('unauthenticated');
  await context.close();
});

test('an unknown username fails like a wrong password', async ({ request }) => {
  const wrong = await request.post('/api/v1/auth/login', {
    headers,
    data: { username: ADMIN_USERNAME, password: 'not-the-password' }
  });
  const unknown = await request.post('/api/v1/auth/login', {
    headers,
    data: { username: 'nobody-at-all', password: 'not-the-password' }
  });
  expect(wrong.status()).toBe(401);
  expect(unknown.status()).toBe(401);
  const wrongBody = (await wrong.json()) as { code: string; message: string };
  const unknownBody = (await unknown.json()) as { code: string; message: string };
  expect(wrongBody.code).toBe('invalid_credentials');
  expect(unknownBody.code).toBe(wrongBody.code);
  expect(unknownBody.message).toBe(wrongBody.message);
});

test('six failed logins are rate limited', async ({ request }) => {
  // A dedicated name keeps the administrator out of the lock.
  const username = 'rate-limit-probe';
  for (let attempt = 0; attempt < 5; attempt += 1) {
    const response = await request.post('/api/v1/auth/login', {
      headers,
      data: { username, password: 'not-the-password' }
    });
    expect(response.status()).toBe(401);
  }
  const locked = await request.post('/api/v1/auth/login', {
    headers,
    data: { username, password: 'not-the-password' }
  });
  expect(locked.status()).toBe(429);
  const body = (await locked.json()) as { code: string; retry_after_ms: number };
  expect(body.code).toBe('rate_limited');
  expect(body.retry_after_ms).toBeGreaterThan(0);
});

test('a signed-out client sees the login screen and can sign in', async ({ browser }) => {
  // A context without the stored session has to reach the login screen
  // instead of the workspace.
  const context = await browser.newContext({
    baseURL: origin(),
    storageState: { cookies: [], origins: [] }
  });
  const page = await context.newPage();
  await page.goto('/#/chat');
  const heading = page.getByRole('heading', { name: 'Sign in to EggUI' });
  await expect(heading).toBeVisible();

  await page.getByLabel('Username').fill(ADMIN_USERNAME);
  await page.getByLabel('Password').fill('not-the-password');
  await page.getByRole('button', { name: 'Sign in' }).click();
  await expect(page.getByRole('alert')).toContainText('username or the password is wrong');

  await page.getByLabel('Password').fill(ADMIN_PASSWORD);
  await page.getByRole('button', { name: 'Sign in' }).click();
  await expect(heading).toBeHidden();
  await expect(page.locator('.app-shell')).toBeVisible();

  await page.getByRole('button', { name: /Account menu/ }).click();
  await page.locator('.menu-item', { hasText: 'Sign out' }).click();
  await expect(heading).toBeVisible();
  await context.close();
});
