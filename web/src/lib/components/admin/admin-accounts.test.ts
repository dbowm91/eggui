import { describe, expect, it } from 'vitest';
import {
  adminAccountListPath,
  adminAccountRoleLabel,
  adminAccountStateLabel,
  canEnableAdminAccount,
  type AdminAccount
} from '../../admin-accounts';

const activeAccount = { state: 'active' } as Pick<AdminAccount, 'state'>;
const disabledAccount = { state: 'disabled' } as Pick<AdminAccount, 'state'>;

describe('admin account presentation', () => {
  it('encodes account-page cursors and limits in the request URL', () => {
    expect(adminAccountListPath()).toBe('/api/v1/admin/accounts');
    expect(adminAccountListPath({ limit: 2, cursor: 'a1:42:6163' })).toBe(
      '/api/v1/admin/accounts?limit=2&cursor=a1%3A42%3A6163'
    );
  });

  it('labels account roles for the Users table', () => {
    expect(adminAccountRoleLabel('admin')).toBe('Admin');
    expect(adminAccountRoleLabel('user')).toBe('User');
  });

  it('labels active and disabled account states', () => {
    expect(adminAccountStateLabel('active')).toBe('Active');
    expect(adminAccountStateLabel('disabled')).toBe('Disabled');
  });

  it('only offers enable for a disabled account', () => {
    expect(canEnableAdminAccount(disabledAccount)).toBe(true);
    expect(canEnableAdminAccount(activeAccount)).toBe(false);
  });
});
