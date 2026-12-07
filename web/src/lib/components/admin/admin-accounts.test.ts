import { describe, expect, it } from 'vitest';
import {
  adminAccountRoleLabel,
  adminAccountStateLabel,
  canEnableAdminAccount,
  type AdminAccount
} from '../../admin-accounts';

const activeAccount = { state: 'active' } as Pick<AdminAccount, 'state'>;
const disabledAccount = { state: 'disabled' } as Pick<AdminAccount, 'state'>;

describe('admin account presentation', () => {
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
