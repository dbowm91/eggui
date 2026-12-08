import { ApiRequestError } from './api';
import type { ApiError } from './client-api.generated';

export async function adminRequest<T>(url: string, init?: RequestInit): Promise<T> {
  const response = await fetch(url, {
    ...init,
    credentials: 'same-origin',
    headers: { Accept: 'application/json', ...init?.headers }
  });
  if (!response.ok) throw await errorFromResponse(response);
  if (response.status === 204) return undefined as T;
  return response.json() as Promise<T>;
}

export function adminErrorText(cause: unknown, fallback: string): string {
  if (cause instanceof ApiRequestError) return cause.code + ': ' + cause.message;
  return cause instanceof Error && cause.message ? cause.message : fallback;
}

async function errorFromResponse(response: Response): Promise<ApiRequestError> {
  let code = 'request_failed';
  let message = 'Admin request failed (' + response.status + ').';
  try {
    const error = await response.json() as ApiError;
    if (error.code) code = error.code;
    if (error.message) message = error.message;
  } catch {
    // Keep the bounded status fallback when an error body is not JSON.
  }
  return new ApiRequestError(response.status, code, message);
}
