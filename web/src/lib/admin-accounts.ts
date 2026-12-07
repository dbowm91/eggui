import { ApiRequestError } from './api';
import type { ApiError } from './client-api.generated';

export type AdminAccountRole = 'admin' | 'user';
export type AdminAccountState = 'active' | 'disabled';

/**
 * H002 admin-account DTOs are not in the generated client API types yet, so
 * keep their contract types local until the integrator regenerates the schema.
 */
export interface AdminAccount {
  id: string;
  username: string;
  display_name: string;
  role: AdminAccountRole;
  state: AdminAccountState;
  must_change_password: boolean;
  created_at_ms: number;
  last_login_at_ms: number | null;
  disabled_at_ms: number | null;
}

export interface CreateAdminAccountInput {
  username: string;
  password: string;
  display_name?: string;
  role?: AdminAccountRole;
}

export interface PatchAdminAccountInput {
  role?: AdminAccountRole;
  state?: AdminAccountState;
  password?: string;
}

export interface AdminAccountsResponse {
  accounts: AdminAccount[];
}

export interface AdminAccountResponse {
  account: AdminAccount;
}

/** Return all control-plane account fields visible to an administrator. */
export async function listAdminAccounts(): Promise<AdminAccountsResponse> {
  return request<AdminAccountsResponse>('/api/v1/admin/accounts');
}

/** Create an account using the H002 admin API request shape. */
export async function createAdminAccount(input: CreateAdminAccountInput): Promise<AdminAccountResponse> {
  return request<AdminAccountResponse>('/api/v1/admin/accounts', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(input)
  });
}

/** Update an account's role, state, or password. */
export async function patchAdminAccount(
  id: string,
  input: PatchAdminAccountInput
): Promise<AdminAccountResponse> {
  return request<AdminAccountResponse>('/api/v1/admin/accounts/' + encodeURIComponent(id), {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(input)
  });
}

export function adminAccountRoleLabel(role: AdminAccountRole): string {
  return role === 'admin' ? 'Admin' : 'User';
}

export function adminAccountStateLabel(state: AdminAccountState): string {
  return state === 'active' ? 'Active' : 'Disabled';
}

export function canEnableAdminAccount(account: Pick<AdminAccount, 'state'>): boolean {
  return account.state === 'disabled';
}

async function request<T>(url: string, init?: RequestInit): Promise<T> {
  const response = await fetch(url, {
    ...init,
    headers: { Accept: 'application/json', ...init?.headers }
  });
  if (!response.ok) throw await apiErrorFromResponse(response);
  return response.json() as Promise<T>;
}

async function apiErrorFromResponse(response: Response): Promise<ApiRequestError> {
  let code = 'request_failed';
  let message = 'Admin account request failed (' + response.status + ').';
  try {
    const error = await response.json() as ApiError;
    if (error.code) code = error.code;
    if (error.message) message = error.message;
  } catch {
    // Keep the bounded status fallback when the error body is not JSON.
  }
  return new ApiRequestError(response.status, code, message);
}
