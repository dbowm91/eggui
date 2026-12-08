import { expect, test } from '@playwright/test';
import {
  ADMIN_PASSWORD,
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

test('a second account starts empty, cannot read the administrator conversation, and is disabled cleanly', async ({ request }) => {
  const adminCookie = await loginAsAdmin(request);
  const adminHeaders = cookieHeaders(adminCookie);
  const username = 'tenant_' + Date.now() + '_' + Math.random().toString(36).slice(2, 7);
  const firstPassword = ADMIN_PASSWORD + '-tenant-account';
  const nextPassword = CHANGED_PASSWORD + '-tenant-account';
  let accountId: string | undefined;

  try {
    const createdResponse = await request.post('/api/v1/admin/accounts', {
      headers: adminHeaders,
      data: {
        username,
        password: firstPassword,
        display_name: 'H002 isolation account'
      }
    });
    expect(createdResponse.status()).toBe(201);
    const created = (await createdResponse.json()) as {
      account: { id: string; must_change_password: boolean };
    };
    accountId = created.account.id;
    expect(created.account.must_change_password).toBe(true);

    const firstLogin = await request.post('/api/v1/auth/login', {
      headers: jsonHeaders,
      data: { username, password: firstPassword }
    });
    expect(firstLogin.ok()).toBe(true);
    const firstLoginBody = (await firstLogin.json()) as {
      account: { must_change_password: boolean };
    };
    expect(firstLoginBody.account.must_change_password).toBe(true);
    const firstCookie = sessionCookie(firstLogin);
    if (!firstCookie) throw new Error('The second-account login did not set a session cookie.');

    const passwordChange = await request.post('/api/v1/auth/password', {
      headers: cookieHeaders(firstCookie),
      data: { current_password: firstPassword, new_password: nextPassword }
    });
    expect(passwordChange.ok()).toBe(true);

    const secondLogin = await request.post('/api/v1/auth/login', {
      headers: jsonHeaders,
      data: { username, password: nextPassword }
    });
    expect(secondLogin.ok()).toBe(true);
    const secondLoginBody = (await secondLogin.json()) as {
      account: { must_change_password: boolean };
    };
    expect(secondLoginBody.account.must_change_password).toBe(false);
    const secondCookie = sessionCookie(secondLogin);
    if (!secondCookie) throw new Error('The changed-password login did not set a session cookie.');
    const secondHeaders = cookieHeaders(secondCookie);

    const [conversations, messages, memories, bots] = await Promise.all([
      request.get('/api/v1/conversations?include_archived=true&limit=100', { headers: secondHeaders }),
      request.get('/api/v1/search?q=' + encodeURIComponent(username) + '&limit=20&offset=0&include_archived=true', { headers: secondHeaders }),
      request.get('/api/v1/memories', { headers: secondHeaders }),
      request.get('/api/v1/bots', { headers: secondHeaders })
    ]);
    expect(conversations.ok()).toBe(true);
    expect(messages.ok()).toBe(true);
    expect(memories.ok()).toBe(true);
    expect(bots.ok()).toBe(true);
    expect(await conversations.json()).toEqual([]);
    expect(await messages.json()).toEqual([]);
    expect(await memories.json()).toEqual([]);
    expect(await bots.json()).toEqual([]);

    const administratorConversation = await request.post('/api/v1/conversations', {
      headers: adminHeaders,
      data: {}
    });
    expect(administratorConversation.status()).toBe(201);
    const conversation = (await administratorConversation.json()) as { id: string };

    const secondConversationList = await request.get('/api/v1/conversations?include_archived=true&limit=100', {
      headers: secondHeaders
    });
    expect(await secondConversationList.json()).toEqual([]);
    const refusedConversation = await request.get('/api/v1/conversations/' + encodeURIComponent(conversation.id), {
      headers: secondHeaders
    });
    expect(refusedConversation.status()).toBe(404);
    expect((await refusedConversation.json()).code).toBe('conversation_not_found');

    const disabled = await request.patch('/api/v1/admin/accounts/' + encodeURIComponent(accountId), {
      headers: adminHeaders,
      data: { state: 'disabled' }
    });
    expect(disabled.ok()).toBe(true);
    const disabledSession = await request.get('/api/v1/auth/me', { headers: secondHeaders });
    expect(disabledSession.ok()).toBe(false);
  } finally {
    if (accountId) {
      await request
        .patch('/api/v1/admin/accounts/' + encodeURIComponent(accountId), {
          headers: adminHeaders,
          data: { state: 'disabled' }
        })
        .catch(() => undefined);
    }
  }
});
