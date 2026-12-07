import type {
  ApiError,
  AuthSession,
  LoginRequest,
  LogoutResponse,
  PasswordChangeRequest
} from './client-api.generated';

export interface AuthFailure {
  code: string;
  message: string;
  retryAfterMs: number | null;
}

class AuthResponseError extends Error implements AuthFailure {
  readonly code: string;
  readonly retryAfterMs: number | null;

  constructor(code: string, message: string, retryAfterMs: number | null) {
    super(message);
    this.name = 'AuthResponseError';
    this.code = code;
    this.retryAfterMs = retryAfterMs;
  }
}

async function request<T>(path: string, init: RequestInit = {}, forceCodeOnUnauthorized = false): Promise<T> {
  const response = await fetch(path, {
    ...init,
    credentials: 'include',
    headers: { Accept: 'application/json', ...init.headers }
  });

  if (!response.ok) {
    throw await errorFromResponse(response, forceCodeOnUnauthorized && response.status === 401 ? 'unauthenticated' : null);
  }

  return response.json() as Promise<T>;
}

async function errorFromResponse(response: Response, forcedCode: string | null): Promise<AuthResponseError> {
  let code = 'request_failed';
  let message = 'Local server request failed (' + response.status + ').';
  let retryAfterMs: number | null = null;

  try {
    const error = await response.json() as ApiError;
    if (typeof error.code === 'string' && error.code) code = error.code;
    if (typeof error.message === 'string' && error.message) message = error.message;
    if (typeof error.retry_after_ms === 'number'
      && Number.isFinite(error.retry_after_ms)
      && error.retry_after_ms >= 0) {
      retryAfterMs = error.retry_after_ms;
    }
  } catch {
    // Keep the bounded status fallback when an error response has no JSON body.
  }

  return new AuthResponseError(forcedCode ?? code, message, retryAfterMs);
}

export async function login(username: string, password: string): Promise<AuthSession> {
  const body: LoginRequest = { username, password };
  return request<AuthSession>('/api/v1/auth/login', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body)
  });
}

export async function fetchSession(): Promise<AuthSession> {
  return request<AuthSession>('/api/v1/auth/me', {}, true);
}

export async function logout(): Promise<boolean> {
  const response = await request<LogoutResponse>('/api/v1/auth/logout', { method: 'POST' });
  return response.revoked;
}

export async function changePassword(currentPassword: string, newPassword: string): Promise<AuthSession> {
  const body: PasswordChangeRequest = {
    current_password: currentPassword,
    new_password: newPassword
  };
  return request<AuthSession>('/api/v1/auth/password', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body)
  });
}
