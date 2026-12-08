import { adminRequest } from './admin-api';
import type {
  AdminAuditList,
  AdminRoleList,
  AdminRoleResponse,
  AdminRevokeResponse,
  AdminServerSettings,
  AdminSessionList,
  CreateRoleRequest,
  UpdateAdminServerSettingsRequest,
  UpdateRoleRequest
} from './client-api.generated';

export interface AdminAuditFilters {
  action?: string;
  actor?: string;
  since?: number;
  limit?: number;
}

export async function listAdminRoles(): Promise<AdminRoleList> {
  return adminRequest<AdminRoleList>('/api/v1/admin/roles');
}

export async function createAdminRole(input: CreateRoleRequest): Promise<AdminRoleResponse> {
  return adminRequest<AdminRoleResponse>('/api/v1/admin/roles', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(input)
  });
}

export async function updateAdminRole(id: string, input: UpdateRoleRequest): Promise<AdminRoleResponse> {
  return adminRequest<AdminRoleResponse>('/api/v1/admin/roles/' + encodeURIComponent(id), {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(input)
  });
}

export async function deleteAdminRole(id: string): Promise<AdminRevokeResponse> {
  return adminRequest<AdminRevokeResponse>('/api/v1/admin/roles/' + encodeURIComponent(id), { method: 'DELETE' });
}

export async function listAdminSessions(): Promise<AdminSessionList> {
  return adminRequest<AdminSessionList>('/api/v1/admin/sessions');
}

export async function revokeAdminSession(id: string): Promise<AdminRevokeResponse> {
  return adminRequest<AdminRevokeResponse>('/api/v1/admin/sessions/' + encodeURIComponent(id), { method: 'DELETE' });
}

export function adminAuditQuery(filters: AdminAuditFilters): string {
  const query = new URLSearchParams();
  const action = filters.action?.trim();
  const actor = filters.actor?.trim();
  if (action) query.set('action', action);
  if (actor) query.set('actor', actor);
  if (filters.since !== undefined && Number.isFinite(filters.since)) query.set('since', String(Math.trunc(filters.since)));
  if (filters.limit !== undefined && Number.isFinite(filters.limit)) {
    query.set('limit', String(Math.min(500, Math.max(1, Math.trunc(filters.limit)))));
  }
  return query.toString();
}

export async function listAdminAudit(filters: AdminAuditFilters): Promise<AdminAuditList> {
  const query = adminAuditQuery(filters);
  return adminRequest<AdminAuditList>('/api/v1/admin/audit' + (query ? '?' + query : ''));
}

export async function getAdminServerSettings(): Promise<AdminServerSettings> {
  return adminRequest<AdminServerSettings>('/api/v1/admin/server');
}

export async function updateAdminServerSettings(
  input: UpdateAdminServerSettingsRequest
): Promise<AdminRevokeResponse> {
  return adminRequest<AdminRevokeResponse>('/api/v1/admin/server', {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(input)
  });
}
