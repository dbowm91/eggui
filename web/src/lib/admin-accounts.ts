import { adminRequest } from './admin-api';
import type {
  AdminAccount as AdminAccountDto,
  AdminAccountList,
  AdminAccountResponse,
  CreateAccountRequest,
  UpdateAccountRequest
} from './client-api.generated';

export type AdminAccount = AdminAccountDto;
export type AdminAccountRole = string;
export type AdminAccountState = string;
export type CreateAdminAccountInput = CreateAccountRequest;
export type PatchAdminAccountInput = UpdateAccountRequest;
export type AdminAccountsResponse = AdminAccountList;

/** Build the account-page URL while keeping the opaque cursor encoded as one query value. */
export function adminAccountListPath(options: { limit?: number; cursor?: string | null } = {}): string {
  const query = new URLSearchParams();
  if (options.limit !== undefined) query.set('limit', String(options.limit));
  if (options.cursor) query.set('cursor', options.cursor);
  const suffix = query.toString();
  return '/api/v1/admin/accounts' + (suffix ? '?' + suffix : '');
}

/** Return one bounded control-plane account page; this endpoint contains no account content. */
export async function listAdminAccounts(options: { limit?: number; cursor?: string | null } = {}): Promise<AdminAccountsResponse> {
  return adminRequest<AdminAccountsResponse>(adminAccountListPath(options));
}

export async function createAdminAccount(input: CreateAdminAccountInput): Promise<AdminAccountResponse> {
  return adminRequest<AdminAccountResponse>('/api/v1/admin/accounts', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(input)
  });
}

export async function patchAdminAccount(id: string, input: PatchAdminAccountInput): Promise<AdminAccountResponse> {
  return adminRequest<AdminAccountResponse>('/api/v1/admin/accounts/' + encodeURIComponent(id), {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(input)
  });
}

export async function revokeAdminAccountSessions(id: string) {
  return adminRequest<import('./client-api.generated').AdminRevokeResponse>(
    '/api/v1/admin/accounts/' + encodeURIComponent(id) + '/sessions',
    { method: 'DELETE' }
  );
}

export function adminAccountRoleLabel(role: AdminAccountRole): string {
  if (role === 'admin') return 'Admin';
  if (role === 'user') return 'User';
  return role;
}

export function adminAccountStateLabel(state: AdminAccountState): string {
  if (state === 'active') return 'Active';
  if (state === 'disabled') return 'Disabled';
  return state;
}

export function canEnableAdminAccount(account: Pick<AdminAccount, 'state'>): boolean {
  return account.state === 'disabled';
}
