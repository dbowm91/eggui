import { expect, test } from '@playwright/test';
import {
  ADMIN_PASSWORD,
  ADMIN_USERNAME,
  SESSION_COOKIE,
  adminLoginResponse,
  origin,
  sessionCookie
} from './auth';

const jsonHeaders = { Origin: origin(), 'Content-Type': 'application/json' };
const servedOverTls = origin().startsWith('https://');

function cookieHeaders(cookie: string): Record<string, string> {
  return { ...jsonHeaders, Cookie: `${SESSION_COOKIE}=${cookie}` };
}

test.describe('H031 front-door browser gate', () => {
  test('the unauthenticated front door serves the sign-in shell with security headers', async ({
    browser,
    request
  }) => {
    const shell = await request.get('/');
    expect(shell.status()).toBe(200);
    const headers = shell.headers();
    expect(headers['content-security-policy'] ?? '').toContain("frame-ancestors 'none'");
    expect(headers['x-content-type-options'] ?? '').toBe('nosniff');
    if (servedOverTls) {
      expect(headers['strict-transport-security'] ?? '').toContain('max-age=');
    }

    const context = await browser.newContext({
      baseURL: origin(),
      storageState: { cookies: [], origins: [] },
      ignoreHTTPSErrors: process.env.EGGUI_E2E_IGNORE_HTTPS_ERRORS === '1'
    });
    const page = await context.newPage();
    await page.goto('/#/chat');
    await expect(page.getByRole('heading', { name: 'Sign in to EggUI' })).toBeVisible();
    await expect(page.locator('.app-shell')).toBeHidden();
    await context.close();
  });

  test('a browser signs in through the front door', async ({ browser }) => {
    const context = await browser.newContext({
      baseURL: origin(),
      storageState: { cookies: [], origins: [] },
      ignoreHTTPSErrors: process.env.EGGUI_E2E_IGNORE_HTTPS_ERRORS === '1'
    });
    const page = await context.newPage();
    await page.goto('/#/chat');
    await page.getByLabel('Username').fill(ADMIN_USERNAME);
    await page.getByLabel('Password').fill(ADMIN_PASSWORD);
    await page.getByRole('button', { name: 'Sign in' }).click();
    await expect(page.locator('.app-shell')).toBeVisible({ timeout: 30_000 });
    await context.close();
  });

  test('an authenticated API call through the front door succeeds', async ({ request }) => {
    const login = await adminLoginResponse(request);
    expect(login.status()).toBe(200);
    const cookie = sessionCookie(login);
    if (!cookie) throw new Error('the login did not set a session cookie');

    const response = await request.get('/api/v1/conversations', {
      headers: cookieHeaders(cookie)
    });
    expect(response.status()).toBe(200);
  });

  test('unknown and wrong-password logins answer with the same refusal', async ({
    request
  }) => {
    const wrong = await request.post('/api/v1/auth/login', {
      headers: jsonHeaders,
      data: { username: ADMIN_USERNAME, password: 'not-the-password' }
    });
    const unknown = await request.post('/api/v1/auth/login', {
      headers: jsonHeaders,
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
});
