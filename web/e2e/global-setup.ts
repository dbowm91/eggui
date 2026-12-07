import { request as playwrightRequest } from '@playwright/test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname } from 'node:path';
import { SESSION_COOKIE, STATE_PATH, loginAsAdmin, origin } from './auth';

/**
 * Log the administrator in once and store the session for the browser
 * contexts. Every spec then starts with a live session, which is the
 * shared login the account boundary needs.
 */
export default async function globalSetup(): Promise<void> {
  const context = await playwrightRequest.newContext({ baseURL: origin() });
  try {
    const cookie = await loginAsAdmin(context);
    const state = {
      cookies: [
        {
          name: SESSION_COOKIE,
          value: cookie,
          domain: '127.0.0.1',
          path: '/',
          expires: -1,
          httpOnly: true,
          secure: false,
          sameSite: 'Lax'
        }
      ],
      origins: []
    };
    mkdirSync(dirname(STATE_PATH), { recursive: true });
    writeFileSync(STATE_PATH, `${JSON.stringify(state, null, 2)}\n`);
  } finally {
    await context.dispose();
  }
}
