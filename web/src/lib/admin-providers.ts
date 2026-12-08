import { adminRequest } from './admin-api';

export interface ProviderGrant {
  id: string;
  subject_type: 'account' | 'role';
  subject_id: string;
}

export interface AdminGlobalProvider {
  id: string;
  name: string;
  kind: string;
  base_url: string;
  discovery_url: string | null;
  enabled: boolean;
  authentication_configured: boolean;
  grants: ProviderGrant[];
}

export interface GlobalProviderInput {
  name: string;
  kind: string;
  base_url: string;
  discovery_url: string | null;
  api_key?: string;
  api_key_env?: string;
  clear_credentials: boolean;
  clear_discovery_url: boolean;
}

export interface AccountQuota {
  account_id: string;
  global_daily_token_budget: number | null;
  storage_bytes: number | null;
  coding_workspaces: number | null;
}

export async function listAdminGlobalProviders(): Promise<{ providers: AdminGlobalProvider[] }> {
  return adminRequest('/api/v1/admin/providers');
}

export async function createAdminGlobalProvider(input: GlobalProviderInput): Promise<AdminGlobalProvider> {
  return adminRequest('/api/v1/admin/providers', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(input)
  });
}

export async function updateAdminGlobalProvider(id: string, input: GlobalProviderInput): Promise<AdminGlobalProvider> {
  return adminRequest('/api/v1/admin/providers/' + encodeURIComponent(id), {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(input)
  });
}

export async function setAdminGlobalProviderEnabled(id: string, enabled: boolean): Promise<{ id: string; enabled: boolean }> {
  return adminRequest('/api/v1/admin/providers/' + encodeURIComponent(id), {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ enabled })
  });
}

export async function addAdminProviderGrant(
  providerId: string,
  subject: { subject_type: 'account' | 'role'; subject_id: string }
): Promise<ProviderGrant> {
  return adminRequest('/api/v1/admin/providers/' + encodeURIComponent(providerId) + '/grants', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(subject)
  });
}

export async function revokeAdminProviderGrant(providerId: string, grantId: string): Promise<void> {
  return adminRequest('/api/v1/admin/providers/' + encodeURIComponent(providerId) + '/grants/' + encodeURIComponent(grantId), {
    method: 'DELETE'
  });
}

export async function getAdminAccountQuota(accountId: string): Promise<AccountQuota> {
  return adminRequest('/api/v1/admin/quotas/' + encodeURIComponent(accountId));
}

export async function setAdminAccountQuota(
  accountId: string,
  quota: Omit<AccountQuota, 'account_id'>
): Promise<AccountQuota> {
  return adminRequest('/api/v1/admin/quotas/' + encodeURIComponent(accountId), {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(quota)
  });
}
