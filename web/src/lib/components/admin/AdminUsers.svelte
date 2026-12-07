<script lang="ts">
  import { onMount } from 'svelte';
  import { ApiRequestError } from '../../api';
  import {
    adminAccountRoleLabel,
    adminAccountStateLabel,
    canEnableAdminAccount,
    createAdminAccount,
    listAdminAccounts,
    patchAdminAccount,
    type AdminAccount,
    type AdminAccountRole,
    type AdminAccountState,
    type PatchAdminAccountInput
  } from '../../admin-accounts';

  let accounts = $state<AdminAccount[]>([]);
  let roleDrafts = $state<Record<string, AdminAccountRole>>({});
  let passwordDrafts = $state<Record<string, string>>({});
  let loading = $state(true);
  let loadError = $state('');
  let actionError = $state('');
  let notice = $state('');
  let busyForm = $state(false);
  let busyAccountId = $state<string | null>(null);
  let createUsername = $state('');
  let createPassword = $state('');
  let createDisplayName = $state('');
  let createRole = $state<AdminAccountRole>('user');

  const actionPending = $derived(busyForm || busyAccountId !== null);

  onMount(() => { void loadAccounts(); });

  async function loadAccounts(): Promise<void> {
    loading = true;
    loadError = '';
    try {
      const response = await listAdminAccounts();
      accounts = response.accounts;
      const nextRoles: Record<string, AdminAccountRole> = {};
      const nextPasswords: Record<string, string> = {};
      for (const account of accounts) {
        nextRoles[account.id] = account.role;
        nextPasswords[account.id] = passwordDrafts[account.id] ?? '';
      }
      roleDrafts = nextRoles;
      passwordDrafts = nextPasswords;
    } catch (cause) {
      loadError = errorText(cause, 'Accounts could not be loaded.');
    } finally {
      loading = false;
    }
  }

  async function handleCreate(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (actionPending) return;
    busyForm = true;
    actionError = '';
    notice = '';
    const displayName = createDisplayName.trim();
    try {
      const response = await createAdminAccount({
        username: createUsername.trim(),
        password: createPassword,
        ...(displayName ? { display_name: displayName } : {}),
        role: createRole
      });
      accounts = [response.account, ...accounts.filter(account => account.id !== response.account.id)];
      roleDrafts = { ...roleDrafts, [response.account.id]: response.account.role };
      passwordDrafts = { ...passwordDrafts, [response.account.id]: '' };
      createUsername = '';
      createPassword = '';
      createDisplayName = '';
      createRole = 'user';
      notice = 'Account created for ' + response.account.username + '.';
    } catch (cause) {
      actionError = errorText(cause, 'The account could not be created.');
    } finally {
      busyForm = false;
    }
  }

  async function changeAccount(
    account: AdminAccount,
    input: PatchAdminAccountInput,
    successMessage: string
  ): Promise<void> {
    if (actionPending) return;
    busyAccountId = account.id;
    actionError = '';
    notice = '';
    try {
      const response = await patchAdminAccount(account.id, input);
      accounts = accounts.map(row => row.id === response.account.id ? response.account : row);
      roleDrafts = { ...roleDrafts, [response.account.id]: response.account.role };
      if (input.password !== undefined) {
        passwordDrafts = { ...passwordDrafts, [response.account.id]: '' };
      }
      notice = successMessage;
    } catch (cause) {
      actionError = errorText(cause, 'The account could not be updated.');
    } finally {
      busyAccountId = null;
    }
  }

  function saveRole(account: AdminAccount): void {
    const role = roleDrafts[account.id] ?? account.role;
    if (role === account.role) return;
    void changeAccount(account, { role }, 'Role updated for ' + account.username + '.');
  }

  function changeState(account: AdminAccount): void {
    const state: AdminAccountState = canEnableAdminAccount(account) ? 'active' : 'disabled';
    const message = state === 'active' ? 'Account enabled.' : 'Account disabled.';
    void changeAccount(account, { state }, message);
  }

  function resetPassword(account: AdminAccount): void {
    const password = passwordDrafts[account.id] ?? '';
    if (!password) {
      actionError = 'Enter a new password before resetting this account.';
      notice = '';
      return;
    }
    void changeAccount(account, { password }, 'Password reset for ' + account.username + '. They must change it at next login.');
  }

  function formatLastLogin(value: number | null): string {
    return value === null ? 'Never' : new Date(value).toLocaleString();
  }

  function errorText(cause: unknown, fallback: string): string {
    if (cause instanceof ApiRequestError) return cause.code + ': ' + cause.message;
    return cause instanceof Error && cause.message ? cause.message : fallback;
  }
</script>

<main class="page-scroll admin-users-page">
  <div class="page-container">
    <header class="page-header">
      <div>
        <p class="eyebrow">Administration</p>
        <h1>Users</h1>
        <p>Create accounts and manage their access to this EggUI server.</p>
      </div>
      <button class="btn btn--secondary" type="button" disabled={loading || actionPending} onclick={() => void loadAccounts()}>
        {loading ? 'Refreshing…' : 'Refresh accounts'}
      </button>
    </header>

    <section class="card admin-users-create" aria-labelledby="admin-users-create-heading">
      <div>
        <h2 id="admin-users-create-heading">Create account</h2>
        <p>Passwords are validated by the server; its error code is shown if creation is rejected.</p>
      </div>
      <form class="admin-users-create-form" onsubmit={handleCreate}>
        <label class="field">
          <span>Username</span>
          <input class="input" name="username" autocomplete="off" bind:value={createUsername} required />
        </label>
        <label class="field">
          <span>Password</span>
          <input class="input" type="password" name="password" autocomplete="new-password" bind:value={createPassword} required />
        </label>
        <label class="field">
          <span>Display name <small>(optional)</small></span>
          <input class="input" name="display_name" autocomplete="off" bind:value={createDisplayName} />
        </label>
        <label class="field">
          <span>Role</span>
          <select class="input" name="role" bind:value={createRole}>
            <option value="user">User</option>
            <option value="admin">Admin</option>
          </select>
        </label>
        <button class="btn btn--primary" type="submit" disabled={actionPending}>
          {busyForm ? 'Creating…' : 'Create account'}
        </button>
      </form>
    </section>

    {#if actionError}<p class="admin-users-error" role="alert">{actionError}</p>{/if}
    {#if notice}<p class="admin-users-notice" role="status" aria-live="polite">{notice}</p>{/if}

    {#if loading && accounts.length === 0}
      <p class="admin-users-status" role="status" aria-live="polite">Loading accounts…</p>
    {:else}
      {#if loadError}
        <section class="card admin-users-error-card" role="alert">
          <p>{loadError}</p>
          <button class="btn btn--secondary" type="button" disabled={loading} onclick={() => void loadAccounts()}>Try again</button>
        </section>
      {/if}
      {#if accounts.length === 0 && !loading && !loadError}
        <section class="card admin-users-empty" aria-labelledby="admin-users-empty-heading">
          <h2 id="admin-users-empty-heading">No accounts yet</h2>
          <p>Create the first account using the form above.</p>
        </section>
      {:else if accounts.length > 0}
        <section class="card admin-users-list" aria-labelledby="admin-users-list-heading">
          <header class="admin-users-list-header">
            <div>
              <h2 id="admin-users-list-heading">Accounts</h2>
              <p>{accounts.length} {accounts.length === 1 ? 'account' : 'accounts'}</p>
            </div>
            <p class="admin-users-password-note">A reset password forces a change at the next login.</p>
          </header>
          <div class="admin-users-table-scroll">
            <table>
              <thead>
                <tr>
                  <th scope="col">Username</th>
                  <th scope="col">Display name</th>
                  <th scope="col">Role</th>
                  <th scope="col">State</th>
                  <th scope="col">Last login</th>
                  <th scope="col">Account actions</th>
                </tr>
              </thead>
              <tbody>
                {#each accounts as account (account.id)}
                  <tr>
                    <th scope="row">{account.username}</th>
                    <td>{account.display_name || '—'}</td>
                    <td>{adminAccountRoleLabel(account.role)}</td>
                    <td>{adminAccountStateLabel(account.state)}</td>
                    <td>{formatLastLogin(account.last_login_at_ms)}</td>
                    <td>
                      <div class="admin-users-row-actions">
                        <div class="admin-users-action-group">
                          <label for={'admin-role-' + account.id}>Change role for {account.username}</label>
                          <select
                            class="input"
                            id={'admin-role-' + account.id}
                            value={roleDrafts[account.id] ?? account.role}
                            onchange={event => { roleDrafts = { ...roleDrafts, [account.id]: event.currentTarget.value as AdminAccountRole }; }}
                          >
                            <option value="user">User</option>
                            <option value="admin">Admin</option>
                          </select>
                          <button class="btn btn--secondary btn--sm" type="button" disabled={actionPending || (roleDrafts[account.id] ?? account.role) === account.role} onclick={() => saveRole(account)}>Save role</button>
                        </div>
                        <div class="admin-users-action-group">
                          <label for={'admin-password-' + account.id}>New password for {account.username}</label>
                          <input
                            class="input"
                            id={'admin-password-' + account.id}
                            type="password"
                            autocomplete="new-password"
                            value={passwordDrafts[account.id] ?? ''}
                            oninput={event => { passwordDrafts = { ...passwordDrafts, [account.id]: event.currentTarget.value }; }}
                          />
                          <button class="btn btn--secondary btn--sm" type="button" disabled={actionPending} onclick={() => resetPassword(account)}>Reset password</button>
                        </div>
                        <button class="btn btn--secondary btn--sm" type="button" disabled={actionPending} onclick={() => changeState(account)}>
                          {canEnableAdminAccount(account) ? 'Enable' : 'Disable'} account
                        </button>
                      </div>
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        </section>
      {/if}
    {/if}
  </div>
</main>

<style>
  .admin-users-page .page-container { display: grid; gap: 1rem; }
  .admin-users-create, .admin-users-list { display: grid; gap: 1rem; }
  .admin-users-create h2, .admin-users-list h2, .admin-users-empty h2 { margin: 0; }
  .admin-users-create p, .admin-users-list-header p, .admin-users-empty p, .admin-users-password-note { margin: .35rem 0 0; color: var(--muted); }
  .admin-users-create-form { display: grid; grid-template-columns: repeat(auto-fit, minmax(12rem, 1fr)); align-items: end; gap: .75rem; }
  .admin-users-create-form button { min-height: 2.5rem; }
  .admin-users-error, .admin-users-status, .admin-users-notice { margin: 0; }
  .admin-users-error, .admin-users-error-card { color: var(--danger, #a32d2d); }
  .admin-users-error-card { display: flex; align-items: center; justify-content: space-between; gap: 1rem; }
  .admin-users-list-header { display: flex; align-items: flex-start; justify-content: space-between; gap: 1rem; flex-wrap: wrap; }
  .admin-users-table-scroll { min-width: 0; overflow-x: auto; }
  table { width: 100%; border-collapse: collapse; text-align: left; }
  th, td { padding: .65rem .75rem; border-top: 1px solid var(--border); vertical-align: top; }
  thead th { border-top: 0; color: var(--muted); font-size: .8rem; font-weight: 600; }
  tbody th { font-weight: 600; }
  .admin-users-row-actions { display: grid; min-width: 15rem; gap: .6rem; }
  .admin-users-action-group { display: grid; grid-template-columns: minmax(8rem, 1fr) auto; align-items: end; gap: .35rem .5rem; }
  .admin-users-action-group label { grid-column: 1 / -1; color: var(--muted); font-size: .75rem; }
  .admin-users-action-group .input { min-width: 0; min-height: 2rem; padding: .35rem .5rem; font-size: .85rem; }
  .admin-users-empty { display: grid; gap: .5rem; }
  .admin-users-empty p, .admin-users-error-card p { margin: 0; }
  @media (max-width: 640px) {
    .admin-users-error-card { align-items: flex-start; flex-direction: column; }
    .admin-users-list-header { display: grid; }
  }
</style>
