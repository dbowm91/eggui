<script lang="ts">
  import { onMount } from 'svelte';
  import { app } from '../../app-state.svelte';
  import {
    adminAccountRoleLabel,
    adminAccountStateLabel,
    canEnableAdminAccount,
    createAdminAccount,
    listAdminAccounts,
    patchAdminAccount,
    type AdminAccount,
    type CreateAdminAccountInput,
    type PatchAdminAccountInput
  } from '../../admin-accounts';
  import { adminErrorText } from '../../admin-api';
  import { listAdminRoles, listAdminSessions } from '../../admin-control';
  import type { AdminRole } from '../../client-api.generated';

  let accounts = $state<AdminAccount[]>([]);
  let roles = $state<AdminRole[]>([]);
  let sessionCounts = $state<Record<string, number> | null>(null);
  let auxiliaryErrors = $state<string[]>([]);
  let roleDrafts = $state<Record<string, string>>({});
  let passwordDrafts = $state<Record<string, string>>({});
  let loading = $state(true);
  let loadingMore = $state(false);
  let nextCursor = $state<string | null>(null);
  let loadError = $state('');
  let actionError = $state('');
  let notice = $state('');
  let busyForm = $state(false);
  let busyAccountId = $state<string | null>(null);
  let createUsername = $state('');
  let createPassword = $state('');
  let createDisplayName = $state('');
  let createRole = $state('user');

  const actionPending = $derived(busyForm || busyAccountId !== null);
  const canWriteAccounts = $derived(app.session?.account.permissions.includes('accounts.write') ?? false);

  onMount(() => { void loadUsers(); });

  async function loadUsers(): Promise<void> {
    loading = true;
    nextCursor = null;
    loadError = '';
    auxiliaryErrors = [];
    try {
      const [accountResult, roleResult, sessionResult] = await Promise.allSettled([
        listAdminAccounts({ limit: 100 }),
        listAdminRoles(),
        listAdminSessions()
      ]);
      if (accountResult.status === 'rejected') {
        loadError = adminErrorText(accountResult.reason, 'Accounts could not be loaded.');
        return;
      }

      accounts = accountResult.value.accounts;
      nextCursor = accountResult.value.next_cursor ?? null;
      const nextRoles: Record<string, string> = {};
      const nextPasswords: Record<string, string> = {};
      for (const account of accounts) {
        nextRoles[account.id] = account.role;
        nextPasswords[account.id] = passwordDrafts[account.id] ?? '';
      }
      roleDrafts = nextRoles;
      passwordDrafts = nextPasswords;

      const errors: string[] = [];
      if (roleResult.status === 'fulfilled') {
        roles = roleResult.value.roles;
      } else {
        roles = [];
        errors.push('Roles: ' + adminErrorText(roleResult.reason, 'Role choices could not be loaded.'));
      }
      if (sessionResult.status === 'fulfilled') {
        const counts: Record<string, number> = {};
        for (const session of sessionResult.value.sessions) {
          counts[session.account_id] = (counts[session.account_id] ?? 0) + 1;
        }
        sessionCounts = counts;
      } else {
        sessionCounts = null;
        errors.push('Session counts: ' + adminErrorText(sessionResult.reason, 'Session counts could not be loaded.'));
      }
      auxiliaryErrors = errors;
    } catch (cause) {
      loadError = adminErrorText(cause, 'Users could not be loaded.');
    } finally {
      loading = false;
    }
  }

  async function loadMore(): Promise<void> {
    if (!nextCursor || loadingMore) return;
    loadingMore = true;
    loadError = '';
    try {
      const page = await listAdminAccounts({ limit: 100, cursor: nextCursor });
      accounts = [...accounts, ...page.accounts];
      nextCursor = page.next_cursor ?? null;
      const nextRoles = { ...roleDrafts };
      const nextPasswords = { ...passwordDrafts };
      for (const account of page.accounts) {
        nextRoles[account.id] = account.role;
        nextPasswords[account.id] = passwordDrafts[account.id] ?? '';
      }
      roleDrafts = nextRoles;
      passwordDrafts = nextPasswords;
    } catch (cause) {
      loadError = adminErrorText(cause, 'More accounts could not be loaded.');
    } finally {
      loadingMore = false;
    }
  }

  function roleNamesFor(account?: AdminAccount): string[] {
    const names = roles.map(role => role.name);
    if (!names.includes('user')) names.unshift('user');
    if (!names.includes('admin')) names.push('admin');
    if (account && !names.includes(account.role)) names.unshift(account.role);
    return names;
  }

  async function handleCreate(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (actionPending) return;
    busyForm = true;
    actionError = '';
    notice = '';
    const displayName = createDisplayName.trim();
    const input: CreateAdminAccountInput = {
      username: createUsername.trim(),
      password: createPassword,
      display_name: displayName || null,
      role: createRole || null
    };
    try {
      const response = await createAdminAccount(input);
      createUsername = '';
      createPassword = '';
      createDisplayName = '';
      createRole = 'user';
      notice = 'Account created for ' + response.account.username + '. The temporary password must be changed at first sign-in.';
      await loadUsers();
    } catch (cause) {
      actionError = adminErrorText(cause, 'The account could not be created.');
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
      roleDrafts = { ...roleDrafts, [response.account.id]: response.account.role };
      if (input.password !== null) passwordDrafts = { ...passwordDrafts, [response.account.id]: '' };
      notice = successMessage;
      await loadUsers();
    } catch (cause) {
      actionError = adminErrorText(cause, 'The account could not be updated.');
    } finally {
      busyAccountId = null;
    }
  }

  function saveRole(account: AdminAccount): void {
    const role = roleDrafts[account.id] ?? account.role;
    if (role === account.role) return;
    void changeAccount(account, { password: null, role, state: null }, 'Role updated for ' + account.username + '.');
  }

  function changeState(account: AdminAccount): void {
    const state = canEnableAdminAccount(account) ? 'active' : 'disabled';
    const message = state === 'active' ? 'Account enabled.' : 'Account disabled and its sessions revoked.';
    void changeAccount(account, { password: null, role: null, state }, message);
  }

  function resetPassword(account: AdminAccount): void {
    const password = passwordDrafts[account.id] ?? '';
    if (!password) return;
    void changeAccount(account, { password, role: null, state: null }, 'Temporary password set for ' + account.username + '; it must be changed at next sign-in.');
  }

  function sessionCount(account: AdminAccount): string {
    return sessionCounts === null ? 'Unavailable' : String(sessionCounts[account.id] ?? 0);
  }

  function formatLastLogin(value: number | null): string {
    return value === null ? 'Never' : new Date(value).toLocaleString();
  }
</script>

<section class="admin-users-page" aria-labelledby="admin-users-heading">
  <header class="admin-tab-header">
    <div>
      <h2 id="admin-users-heading">Users</h2>
      <p>Create accounts and manage role, state, temporary passwords and live sessions.</p>
    </div>
    <button class="btn btn--secondary" type="button" disabled={loading || actionPending} onclick={() => void loadUsers()}>
      {loading ? 'Refreshing…' : 'Refresh users'}
    </button>
  </header>

  {#if canWriteAccounts}
  <section class="card admin-users-create" aria-labelledby="admin-users-create-heading">
    <div>
      <h3 id="admin-users-create-heading">Create account</h3>
      <p>Passwords are sent only to the account endpoint and are never displayed in responses.</p>
    </div>
    <form class="admin-users-create-form" onsubmit={handleCreate}>
      <label class="field">
        <span>Username</span>
        <input class="input" name="username" autocomplete="off" bind:value={createUsername} required />
      </label>
      <label class="field">
        <span>Temporary password</span>
        <input class="input" type="password" name="password" autocomplete="new-password" bind:value={createPassword} required />
      </label>
      <label class="field">
        <span>Display name <small>(optional)</small></span>
        <input class="input" name="display_name" autocomplete="off" bind:value={createDisplayName} />
      </label>
      <label class="field">
        <span>Role</span>
        <select class="input" name="role" bind:value={createRole}>
          {#each roleNamesFor() as roleName (roleName)}
            <option value={roleName}>{adminAccountRoleLabel(roleName)}</option>
          {/each}
        </select>
      </label>
      <button class="btn btn--primary" type="submit" disabled={actionPending}>
        {busyForm ? 'Creating…' : 'Create account'}
      </button>
    </form>
  </section>
  {:else}
    <p class="admin-users-readonly">This session can read accounts but does not have accounts.write.</p>
  {/if}

  {#if actionError}<p class="admin-users-error" role="alert">{actionError}</p>{/if}
  {#if notice}<p class="admin-users-notice" role="status" aria-live="polite">{notice}</p>{/if}
  {#each auxiliaryErrors as message (message)}
    <p class="admin-users-aux-error" role="status">{message}</p>
  {/each}

  {#if loading && accounts.length === 0}
    <p class="admin-users-status" role="status" aria-live="polite">Loading users…</p>
  {/if}
  {#if loadError}
    <section class="card admin-users-error-card" role="alert">
      <p>{loadError}</p>
      <button class="btn btn--secondary" type="button" disabled={loading} onclick={() => void loadUsers()}>Try again</button>
    </section>
  {/if}
  {#if accounts.length === 0 && !loading && !loadError}
    <section class="card admin-users-empty" aria-labelledby="admin-users-empty-heading">
      <h3 id="admin-users-empty-heading">No accounts yet</h3>
      <p>Create the first account using the form above.</p>
    </section>
  {:else if accounts.length > 0}
    <section class="card admin-users-list" aria-labelledby="admin-users-list-heading">
      <header class="admin-users-list-header">
        <div>
          <h3 id="admin-users-list-heading">Accounts</h3>
          <p>{accounts.length} {accounts.length === 1 ? 'account' : 'accounts'}</p>
        </div>
        <p class="admin-users-password-note">Resetting a password revokes the target's sessions and forces a change.</p>
      </header>
      <div class="admin-users-table-scroll">
        <table>
          <thead>
            <tr>
              <th scope="col">Username</th>
              <th scope="col">Role</th>
              <th scope="col">State</th>
              <th scope="col">Last login</th>
              <th scope="col">Live sessions</th>
              <th scope="col">Account actions</th>
            </tr>
          </thead>
          <tbody>
            {#each accounts as account (account.id)}
              <tr>
                <th scope="row">{account.username}<small>{account.display_name || ''}</small></th>
                <td>{adminAccountRoleLabel(account.role)}</td>
                <td>{adminAccountStateLabel(account.state)}</td>
                <td>{formatLastLogin(account.last_login_at_ms)}</td>
                <td>{sessionCount(account)}</td>
                <td>
                  {#if canWriteAccounts}
                  <div class="admin-users-row-actions">
                    <div class="admin-users-action-group">
                      <label for={'admin-role-' + account.id}>Change role for {account.username}</label>
                      <select
                        class="input"
                        id={'admin-role-' + account.id}
                        value={roleDrafts[account.id] ?? account.role}
                        onchange={event => { roleDrafts = { ...roleDrafts, [account.id]: event.currentTarget.value }; }}
                      >
                        {#each roleNamesFor(account) as roleName (roleName)}
                          <option value={roleName}>{adminAccountRoleLabel(roleName)}</option>
                        {/each}
                      </select>
                      <button class="btn btn--secondary btn--sm" type="button" disabled={actionPending || (roleDrafts[account.id] ?? account.role) === account.role} onclick={() => saveRole(account)}>Save role</button>
                    </div>
                    <div class="admin-users-action-group">
                      <label for={'admin-password-' + account.id}>Temporary password for {account.username}</label>
                      <input
                        class="input"
                        id={'admin-password-' + account.id}
                        type="password"
                        autocomplete="new-password"
                        value={passwordDrafts[account.id] ?? ''}
                        oninput={event => { passwordDrafts = { ...passwordDrafts, [account.id]: event.currentTarget.value }; }}
                      />
                      <button class="btn btn--secondary btn--sm" type="button" disabled={actionPending || !(passwordDrafts[account.id] ?? '')} onclick={() => resetPassword(account)}>Reset password</button>
                    </div>
                    <button class="btn btn--secondary btn--sm" type="button" disabled={actionPending} onclick={() => changeState(account)}>
                      {canEnableAdminAccount(account) ? 'Enable' : 'Disable'} account
                    </button>
                  </div>
                  {:else}<span>Read only</span>{/if}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
      {#if nextCursor}
        <button class="btn btn--secondary" type="button" disabled={loadingMore} onclick={loadMore}>
          {loadingMore ? 'Loading…' : 'Load more accounts'}
        </button>
      {/if}
    </section>
  {/if}
</section>

<style>
  .admin-users-page { display: grid; gap: 1rem; }
  .admin-users-page h3, .admin-users-page p { margin-top: 0; }
  .admin-tab-header, .admin-users-list-header { display: flex; align-items: flex-start; justify-content: space-between; gap: 1rem; flex-wrap: wrap; }
  .admin-tab-header h2, .admin-users-create h3, .admin-users-list h3, .admin-users-empty h3 { margin: 0; }
  .admin-tab-header p, .admin-users-create p, .admin-users-list-header p, .admin-users-empty p, .admin-users-password-note { margin: .35rem 0 0; color: var(--muted); }
  .admin-users-create, .admin-users-list { display: grid; gap: 1rem; }
  .admin-users-create-form { display: grid; grid-template-columns: repeat(auto-fit, minmax(12rem, 1fr)); align-items: end; gap: .75rem; }
  .admin-users-create-form button { min-height: 2.5rem; }
  .admin-users-error, .admin-users-status, .admin-users-notice, .admin-users-aux-error { margin: 0; }
  .admin-users-error, .admin-users-error-card { color: var(--danger, #a32d2d); }
  .admin-users-error-card { display: flex; align-items: center; justify-content: space-between; gap: 1rem; }
  .admin-users-table-scroll { min-width: 0; overflow-x: auto; }
  table { width: 100%; border-collapse: collapse; text-align: left; }
  th, td { padding: .65rem .75rem; border-top: 1px solid var(--border); vertical-align: top; }
  thead th { border-top: 0; color: var(--muted); font-size: var(--fs-base); font-weight: 600; }
  tbody th { font-weight: 600; }
  tbody th small { display: block; color: var(--muted); font-weight: 400; }
  .admin-users-row-actions { display: grid; min-width: 17rem; gap: .6rem; }
  .admin-users-action-group { display: grid; grid-template-columns: minmax(8rem, 1fr) auto; align-items: end; gap: .35rem .5rem; }
  .admin-users-action-group label { grid-column: 1 / -1; color: var(--muted); font-size: var(--fs-md); }
  .admin-users-action-group .input { min-width: 0; min-height: 2rem; padding: .35rem .5rem; font-size: var(--fs-base); }
  .admin-users-empty { display: grid; gap: .5rem; }
  .admin-users-empty p, .admin-users-error-card p { margin: 0; }
  @media (max-width: 640px) { .admin-users-error-card { align-items: flex-start; flex-direction: column; } }
</style>
