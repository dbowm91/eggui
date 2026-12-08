import { request as playwrightRequest } from '@playwright/test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname } from 'node:path';
import { SESSION_COOKIE, STATE_PATH, cookieDomain, loginAsAdmin, origin, secureOrigin } from './auth';

/**
 * The request budgets the gate runs with.
 *
 * H005: every spec in the suite runs against one administrator account from
 * one source address, so the shipped 600-per-minute budget throttles the
 * gate itself: the app shell is answered with `rate_limited` and the suite
 * fails in bulk instead of on a single slow page. The budgets are
 * administrator-settable, so the harness raises them the way an operator
 * would, before the first spec runs.
 */
const REQUESTS_PER_MINUTE = 60_000;
const BURST = 10_000;
const SSE_STREAMS = 32;

/**
 * Raise the request budgets so the suite is not refused by the rate limiter
 * it is testing against.
 */
async function raiseRequestBudgets(
  context: Awaited<ReturnType<typeof playwrightRequest.newContext>>,
  cookie: string
): Promise<void> {
  const response = await context.patch('/api/v1/admin/server', {
    headers: {
      Origin: origin(),
      'Content-Type': 'application/json',
      Cookie: `${SESSION_COOKIE}=${cookie}`
    },
    data: {
      account_requests_per_minute: REQUESTS_PER_MINUTE,
      account_burst: BURST,
      address_requests_per_minute: REQUESTS_PER_MINUTE,
      address_burst: BURST,
      max_sse_streams_per_account: SSE_STREAMS
    }
  });
  if (!response.ok()) {
    throw new Error(`the request budgets could not be raised (${response.status()})`);
  }
}

/**
 * Log the administrator in once and store the session for the browser
 * contexts. Every spec then starts with a live session, which is the
 * shared login the account boundary needs.
 */
export default async function globalSetup(): Promise<void> {
  const context = await playwrightRequest.newContext({ baseURL: origin() });
  try {
    const cookie = await loginAsAdmin(context);
    await raiseRequestBudgets(context, cookie);
    const state = {
      cookies: [
        {
          name: SESSION_COOKIE,
          value: cookie,
          domain: cookieDomain(),
          path: '/',
          expires: -1,
          httpOnly: true,
          secure: secureOrigin(),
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
