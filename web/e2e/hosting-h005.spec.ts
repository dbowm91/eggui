import { expect, test } from '@playwright/test';
import { SESSION_COOKIE, adminLoginResponse, origin, sessionCookie } from './auth';
import { mockProviderUrl } from './test-config';

/**
 * H005: the public-URL browser gate.
 *
 * The gate runs against the deployment origin the harness is pointed at.
 * With `EGGUI_E2E_BASE_URL` set it is a deployment behind a
 * TLS-terminating proxy and the origin is an https URL; without it the
 * same spec runs against the loopback server the harness starts, so the
 * assertions that only hold over TLS are conditional on the scheme.
 */
const jsonHeaders = { Origin: origin(), 'Content-Type': 'application/json' };
const servedOverTls = origin().startsWith('https://');

function cookieHeaders(cookie: string): Record<string, string> {
  return { ...jsonHeaders, Cookie: `${SESSION_COOKIE}=${cookie}` };
}

/** The SSE event ids of a captured stream, in order. */
function eventIds(text: string): number[] {
  return [...text.matchAll(/^id: (\d+)$/gm)].map((match) => Number(match[1]));
}

test.describe('H005 public-URL gate', () => {
  test('the deployment answers the public origin with a hardened session cookie', async ({ request }) => {
    const login = await adminLoginResponse(request);
    expect(login.status()).toBe(200);
    const setCookie =
      login.headersArray().find((header) => header.name.toLowerCase() === 'set-cookie')?.value ?? '';
    expect(setCookie).toContain(`${SESSION_COOKIE}=`);
    expect(setCookie.toLowerCase()).toContain('httponly');
    expect(setCookie.toLowerCase()).toContain('samesite=lax');
    if (servedOverTls) {
      // A session over the public URL must not travel over plain HTTP.
      expect(setCookie.toLowerCase()).toContain('secure');
    }

    const health = await request.get('/api/v1/healthz');
    expect(health.status()).toBe(200);
    const headers = health.headers();
    expect(headers['content-security-policy'] ?? '').toContain("frame-ancestors 'none'");
    expect(headers['x-content-type-options'] ?? '').toBe('nosniff');
    if (servedOverTls) {
      expect(headers['strict-transport-security'] ?? '').toContain('max-age=');
    }
  });

  test('the browser loads the app on the public origin with a live session', async ({ page }) => {
    const response = await page.goto('/#/chat');
    expect(response?.status()).toBe(200);
    await expect(page.getByRole('region', { name: 'Chat workspace' })).toBeVisible({ timeout: 30_000 });
  });

  test('a run streams an answer and the event cursor resumes where it stopped', async ({ request }) => {
    const login = await adminLoginResponse(request);
    const cookie = sessionCookie(login);
    if (!cookie) throw new Error('the login did not set a session cookie');
    const headers = cookieHeaders(cookie);

    const connection = await request.post('/api/v1/connections', {
      headers,
      data: { name: 'H005 fixture provider', base_url: mockProviderUrl }
    });
    expect(connection.status()).toBe(201);
    const connectionId = (await connection.json() as { id: string }).id;

    const conversation = await request.post('/api/v1/conversations', { headers, data: {} });
    expect(conversation.status()).toBe(201);
    const conversationId = (await conversation.json() as { id: string }).id;

    const run = await request.post(`/api/v1/conversations/${conversationId}/runs`, {
      headers,
      data: {
        user_content: 'Stream one answer over the public URL.',
        model_connection_id: connectionId,
        model_id: 'fixture-model'
      }
    });
    expect(run.status()).toBe(202);
    const runId = (await run.json() as { id: string }).id;

    const stream = await request.get(`/api/v1/runs/${runId}/events?after=0`);
    expect(stream.status()).toBe(200);
    const text = await stream.text();
    expect(text).toContain('streamed fixture');
    const ids = eventIds(text);
    expect(ids.length).toBeGreaterThan(1);

    // A reconnect carries the cursor of the last event the client read. The
    // stream then carries only what came after it.
    const resumed = await request.get(`/api/v1/runs/${runId}/events?after=${ids[0]}`);
    expect(resumed.status()).toBe(200);
    const resumedIds = eventIds(await resumed.text());
    expect(resumedIds.length).toBeGreaterThan(0);
    expect(resumedIds.every((id) => id > ids[0])).toBe(true);
  });

  test('an administrator revokes a device session and the revoked session is refused', async ({ request }) => {
    const adminLogin = await adminLoginResponse(request);
    const adminCookie = sessionCookie(adminLogin);
    if (!adminCookie) throw new Error('the administrator login did not set a session cookie');
    const headers = cookieHeaders(adminCookie);

    // A second sign-in is a second device session for the same account.
    const deviceLogin = await adminLoginResponse(request);
    const deviceCookie = sessionCookie(deviceLogin);
    if (!deviceCookie) throw new Error('the device login did not set a session cookie');

    const listed = await request.get('/api/v1/admin/sessions', { headers });
    expect(listed.status()).toBe(200);
    const body = await listed.json() as {
      sessions: Array<{ id: string; current: boolean; username: string }>;
    };
    expect(body.sessions.length).toBeGreaterThan(1);
    const device = body.sessions.find((session) => !session.current);
    expect(device, 'the list must carry a second session to revoke').toBeTruthy();

    const revoked = await request.delete('/api/v1/admin/sessions/' + encodeURIComponent(device!.id), {
      headers
    });
    expect(revoked.status()).toBe(200);
    expect((await revoked.json() as { revoked: boolean }).revoked).toBe(true);

    const afterRevoke = await request.get('/api/v1/conversations', {
      headers: cookieHeaders(deviceCookie)
    });
    expect(afterRevoke.status()).toBe(401);
  });
});
