import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';

vi.mock('../../admin-providers', () => ({
  listAdminGlobalProviders: vi.fn(),
  createAdminGlobalProvider: vi.fn(),
  updateAdminGlobalProvider: vi.fn(),
  setAdminGlobalProviderEnabled: vi.fn(),
  addAdminProviderGrant: vi.fn(),
  revokeAdminProviderGrant: vi.fn(),
  getAdminAccountQuota: vi.fn(),
  setAdminAccountQuota: vi.fn()
}));

import AdminProviders from './AdminProviders.svelte';
import * as adminProviders from '../../admin-providers';
import { app } from '../../app-state.svelte';
import type { AccountQuota } from '../../admin-providers';

function quotaFor(accountId: string): AccountQuota {
  return {
    account_id: accountId,
    global_daily_token_budget: null,
    storage_bytes: 1024,
    coding_workspaces: 2
  };
}

beforeEach(() => {
  vi.mocked(adminProviders.listAdminGlobalProviders).mockResolvedValue({ providers: [] });
  vi.mocked(adminProviders.getAdminAccountQuota).mockReset();
  vi.mocked(adminProviders.setAdminAccountQuota).mockReset();
  app.session = {
    account: {
      display_name: 'Admin',
      id: 'account-admin',
      must_change_password: false,
      permissions: ['providers.global.read', 'providers.global.write'],
      role: 'owner',
      username: 'admin'
    },
    expires_at_ms: Date.now() + 3_600_000
  } as never;
});

afterEach(() => {
  cleanup();
  app.session = null;
  vi.restoreAllMocks();
});

describe('Admin providers quota form', () => {
  it('saves quotas to the loaded account and hides the form when the input changes', async () => {
    vi.mocked(adminProviders.getAdminAccountQuota).mockImplementation(async accountId => quotaFor(accountId));
    vi.mocked(adminProviders.setAdminAccountQuota).mockImplementation(async (accountId, quota) => ({
      account_id: accountId,
      ...quota
    }));

    render(AdminProviders);
    await vi.waitFor(() => expect(adminProviders.listAdminGlobalProviders).toHaveBeenCalled());

    const accountInput = screen.getByLabelText('Account ID') as HTMLInputElement;
    await fireEvent.input(accountInput, { target: { value: 'account-a' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Load quota' }));

    await vi.waitFor(() => expect(screen.getByRole('button', { name: 'Save quotas' })).toBeTruthy());
    expect(adminProviders.getAdminAccountQuota).toHaveBeenCalledWith('account-a');
    expect(screen.getByText('account-a')).toBeTruthy();

    // Editing the Account ID after loading hides the save form: no write can target B yet.
    await fireEvent.input(accountInput, { target: { value: 'account-b' } });
    expect(screen.queryByRole('button', { name: 'Save quotas' })).toBeNull();
    expect(screen.getByText(/load quota again before saving/)).toBeTruthy();

    await fireEvent.click(screen.getByRole('button', { name: 'Load quota' }));
    await vi.waitFor(() => expect(screen.getByRole('button', { name: 'Save quotas' })).toBeTruthy());
    await fireEvent.click(screen.getByRole('button', { name: 'Save quotas' }));

    await vi.waitFor(() => expect(adminProviders.setAdminAccountQuota).toHaveBeenCalledTimes(1));
    expect(adminProviders.setAdminAccountQuota).toHaveBeenCalledWith(
      'account-b',
      expect.objectContaining({ storage_bytes: 1024, coding_workspaces: 2 })
    );
    expect(screen.getByText('Account quotas updated.')).toBeTruthy();
  });
});
