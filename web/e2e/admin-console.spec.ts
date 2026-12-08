import { expect, test, type APIRequestContext, type Browser, type BrowserContext } from '@playwright/test';
import {
  CHANGED_PASSWORD,
  SESSION_COOKIE,
  loginAsAdmin,
  origin,
  sessionCookie
} from './auth';

const jsonHeaders = { Origin: origin(), 'Content-Type': 'application/json' };
const cookieHeaders = (cookie: string) => ({
  ...jsonHeaders,
  Cookie: SESSION_COOKIE + '=' + cookie
});

async function createAccountSession(
  request: APIRequestContext,
  adminCookie: string,
  username: string,
  role: string
): Promise<{ id: string; cookie: string }> {
  const password = 'h003-initial-temporary-password';
  const created = await request.post('/api/v1/admin/accounts', {
    headers: cookieHeaders(adminCookie),
    data: { username, password, display_name: 'H003 browser gate', role }
  });
  expect(created.status()).toBe(201);
  const createdBody = await created.json() as { account: { id: string } };

  const firstLogin = await request.post('/api/v1/auth/login', {
    headers: jsonHeaders,
    data: { username, password }
  });
  expect(firstLogin.ok()).toBe(true);
  const firstCookie = sessionCookie(firstLogin);
  if (!firstCookie) throw new Error('The H003 account login did not set a session cookie.');

  const changed = await request.post('/api/v1/auth/password', {
    headers: cookieHeaders(firstCookie),
    data: { current_password: password, new_password: CHANGED_PASSWORD }
  });
  expect(changed.ok()).toBe(true);

  const secondLogin = await request.post('/api/v1/auth/login', {
    headers: jsonHeaders,
    data: { username, password: CHANGED_PASSWORD }
  });
  expect(secondLogin.ok()).toBe(true);
  const cookie = sessionCookie(secondLogin);
  if (!cookie) throw new Error('The changed-password login did not set a session cookie.');
  return { id: createdBody.account.id, cookie };
}

async function contextWithCookie(browser: Browser, cookie: string): Promise<BrowserContext> {
  const context = await browser.newContext({
    baseURL: origin(),
    storageState: { cookies: [], origins: [] }
  });
  await context.addCookies([{
    name: SESSION_COOKIE,
    value: cookie,
    url: origin(),
    httpOnly: true,
    sameSite: 'Lax',
    secure: false
  }]);
  return context;
}

test('the admin console has six directly routable tabs', async ({ page }) => {
  const tabs = [
    { id: 'users', label: 'Users', heading: 'Users' },
    { id: 'roles', label: 'Roles', heading: 'Roles' },
    { id: 'sessions', label: 'Sessions', heading: 'Sessions' },
    { id: 'audit', label: 'Audit', heading: 'Audit' },
    { id: 'server', label: 'Server', heading: 'Server' },
    { id: 'providers', label: 'Providers', heading: 'Global providers' }
  ];

  for (const tab of tabs) {
    await page.goto('/#/admin/' + tab.id);
    await expect(page.getByRole('tab', { name: tab.label })).toHaveAttribute('aria-selected', 'true');
    await expect(page.getByRole('heading', { name: tab.heading, exact: true })).toBeVisible();
  }
});

test('effective permissions reach only the permitted admin surface; a plain user is forbidden', async ({ browser, request }) => {
  const adminCookie = await loginAsAdmin(request);
  const headers = cookieHeaders(adminCookie);
  const suffix = Date.now().toString(36) + Math.random().toString(36).slice(2, 6);
  const roleName = 'h003-server-reader-' + suffix;
  const readerName = 'h003_reader_' + suffix;
  const userName = 'h003_user_' + suffix;
  const accountIds: string[] = [];
  let readerContext: BrowserContext | null = null;
  let userContext: BrowserContext | null = null;

  try {
    const roleResponse = await request.post('/api/v1/admin/roles', {
      headers,
      data: { name: roleName, permissions: ['server.read'] }
    });
    expect(roleResponse.status()).toBe(201);

    const reader = await createAccountSession(request, adminCookie, readerName, roleName);
    accountIds.push(reader.id);
    readerContext = await contextWithCookie(browser, reader.cookie);
    const readerPage = await readerContext.newPage();
    await readerPage.goto('/#/admin/server');
    await expect(readerPage.getByRole('heading', { name: 'Server', exact: true })).toBeVisible();
    await expect(readerPage.getByText('Control-plane schema version')).toBeVisible();

    await readerPage.goto('/#/admin/users');
    // The console shows the refusal in its own error card, and the shell also
    // raises a toast for the same failure. Name the card, not every alert.
    await expect(
      readerPage.getByRole('alert').filter({ hasText: 'forbidden:' })
    ).toBeVisible();

    const user = await createAccountSession(request, adminCookie, userName, 'user');
    accountIds.push(user.id);
    userContext = await contextWithCookie(browser, user.cookie);
    const userPage = await userContext.newPage();
    await userPage.goto('/#/admin/server');
    await expect(userPage).toHaveURL(/#\/admin\/server$/);
    await expect(userPage.getByRole('heading', { name: 'Access forbidden' })).toBeVisible();
    await expect(userPage.getByRole('tab')).toHaveCount(0);
  } finally {
    await readerContext?.close();
    await userContext?.close();
    for (const accountId of accountIds) {
      await request.patch('/api/v1/admin/accounts/' + encodeURIComponent(accountId), {
        headers,
        data: { state: 'disabled' }
      }).catch(() => undefined);
    }
  }
});
