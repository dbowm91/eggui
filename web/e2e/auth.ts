import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import type { APIRequestContext, APIResponse } from '@playwright/test';

const here = dirname(fileURLToPath(import.meta.url));

/** The session cookie the server sets. */
export const SESSION_COOKIE = 'eggui_session';

/** The administrator the server bootstraps. */
export const ADMIN_USERNAME = 'admin';

/** The password the e2e server is bootstrapped with. The server reads it
 * from EGGUI_BOOTSTRAP_ADMIN_PASSWORD, so the account never carries the
 * default password and no spec has to change it first. */
export const ADMIN_PASSWORD =
  process.env.EGGUI_E2E_ADMIN_PASSWORD ?? 'e2e-admin-password-2026';

/** The password a forced change writes. It is a second candidate so the
 * next run finds the account without a forced change. */
export const CHANGED_PASSWORD =
  process.env.EGGUI_E2E_CHANGED_ADMIN_PASSWORD ?? 'e2e-admin-password-changed';

/** Where the global setup writes the session for the browser contexts. */
export const STATE_PATH = process.env.EGGUI_E2E_STATE_PATH
  ? resolve(process.env.EGGUI_E2E_STATE_PATH)
  : resolve(here, '.auth/state.json');

/**
 * The origin the e2e server answers on.
 *
 * H005: `EGGUI_E2E_BASE_URL` points the gate at a server that is already
 * running somewhere else, such as a deployment behind a TLS-terminating
 * proxy. The harness then talks to that origin instead of the loopback
 * server it starts itself, and every same-origin header carries the public
 * origin the server's allowlist expects.
 */
export function origin(): string {
  const base = process.env.EGGUI_E2E_BASE_URL;
  if (base) return base.replace(/\/+$/, '');
  const port = process.env.EGGUI_E2E_PORT ?? '4173';
  return `http://127.0.0.1:${port}`;
}

/** The host the session cookie belongs to. */
export function cookieDomain(): string {
  return new URL(origin()).hostname;
}

/** Whether the origin is served over TLS. */
export function secureOrigin(): boolean {
  return new URL(origin()).protocol === 'https:';
}

/** The session cookie value a login response set, if any. */
export function sessionCookie(response: APIResponse): string | null {
  for (const header of response.headersArray()) {
    if (header.name.toLowerCase() !== 'set-cookie') continue;
    const [pair] = header.value.split(';');
    const separator = pair.indexOf('=');
    if (separator < 0) continue;
    if (pair.slice(0, separator).trim() !== SESSION_COOKIE) continue;
    const value = pair.slice(separator + 1).trim();
    if (value) return value;
  }
  return null;
}

/**
 * Log in as the administrator and return the response that carried the
 * session.
 *
 * The account is found with one of the candidate passwords. A candidate
 * that still carries the forced change is changed first, and the next
 * candidate logs in with the new password. The response is returned so a
 * gate can read the headers the server set, not only the cookie value.
 */
export async function adminLoginResponse(request: APIRequestContext): Promise<APIResponse> {
  const attempts: Array<{ password: string; change: boolean }> = [
    { password: ADMIN_PASSWORD, change: true },
    { password: 'admin', change: true },
    { password: CHANGED_PASSWORD, change: false }
  ];
  let last = 'no attempt was made';
  for (const attempt of attempts) {
    const response = await request.post('/api/v1/auth/login', {
      headers: { Origin: origin(), 'Content-Type': 'application/json' },
      data: { username: ADMIN_USERNAME, password: attempt.password }
    });
    if (!response.ok()) {
      last = `the login answered ${response.status()}`;
      continue;
    }
    const body = (await response.json()) as { account?: { must_change_password?: boolean } };
    if (body.account?.must_change_password && attempt.change) {
      const changed = await request.post('/api/v1/auth/password', {
        headers: { Origin: origin(), 'Content-Type': 'application/json' },
        data: { current_password: attempt.password, new_password: CHANGED_PASSWORD }
      });
      if (!changed.ok()) {
        throw new Error(`the password change answered ${changed.status()}`);
      }
      continue;
    }
    return response;
  }
  throw new Error(`the administrator could not be logged in (${last})`);
}

/**
 * Log in as the administrator and return the session cookie value.
 */
export async function loginAsAdmin(request: APIRequestContext): Promise<string> {
  const response = await adminLoginResponse(request);
  const cookie = sessionCookie(response);
  if (!cookie) throw new Error('the login did not set a session cookie');
  return cookie;
}

/** The session cookie the global setup stored, if there is one. */
export function storedSessionCookie(): string | null {
  try {
    const state = JSON.parse(readFileSync(STATE_PATH, 'utf8')) as {
      cookies?: Array<{ name: string; value: string }>;
    };
    const cookie = (state.cookies ?? []).find((entry) => entry.name === SESSION_COOKIE);
    return cookie?.value ?? null;
  } catch {
    return null;
  }
}

/** The cookie header for an API request that has no browser context. The
 * Playwright `request` fixture does not read the stored state, so a spec
 * that talks to the API directly has to carry the cookie itself. */
export function authCookieHeader(): Record<string, string> {
  const cookie = storedSessionCookie();
  return cookie ? { Cookie: `${SESSION_COOKIE}=${cookie}` } : {};
}
