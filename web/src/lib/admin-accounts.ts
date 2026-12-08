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

/** Return control-plane account fields only; this endpoint contains no account content. */
export async function listAdminAccounts(): Promise<AdminAccountsResponse> {
  return adminRequest<AdminAccountsResponse>('/api/v1/admin/accounts');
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
