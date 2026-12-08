import { describe, expect, it } from 'vitest';
import { adminAuditQuery } from '../../admin-control';
import { adminPermissionOptions, adminTabFor, adminTabs, adminTabsForPermissions } from '../../admin-tabs';

describe('admin console navigation and contracts', () => {
  it('provides the routed administration tabs in order', () => {
    expect(adminTabs.map(tab => tab.id))
      .toEqual(['users', 'roles', 'sessions', 'audit', 'server', 'providers']);
    expect(adminTabFor(null)).toBe('users');
    expect(adminTabFor('roles')).toBe('roles');
    expect(adminTabFor('providers')).toBe('providers');
    expect(adminTabFor('not-a-tab')).toBe('users');
  });

  it('hides Providers and guards its direct route without global-provider write access', () => {
    const readerTabs = adminTabsForPermissions(['accounts.read', 'providers.global.read']);
    expect(readerTabs.some(tab => tab.id === 'providers')).toBe(false);
    expect(adminTabFor('providers', readerTabs)).toBe('users');

    const writerTabs = adminTabsForPermissions(['accounts.read', 'providers.global.write']);
    expect(writerTabs.some(tab => tab.id === 'providers')).toBe(true);
    expect(adminTabFor('providers', writerTabs)).toBe('providers');
  });

  it('serializes the backend audit filters using milliseconds and a bounded limit', () => {
    expect(adminAuditQuery({ action: 'role.update', actor: 'account-1', since: 1234, limit: 500 }))
      .toBe('action=role.update&actor=account-1&since=1234&limit=500');
    expect(adminAuditQuery({ limit: 900 })).toBe('limit=500');
    expect(adminAuditQuery({ limit: 0 })).toBe('limit=1');
  });

  it('uses the known server permission catalogue labels', () => {
    expect(adminPermissionOptions).toHaveLength(22);
    expect(adminPermissionOptions.find(permission => permission.value === 'server.manage')?.label)
      .toBe('Manage server settings');
  });
});
