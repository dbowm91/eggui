<script lang="ts">
  import { onMount } from 'svelte';
  import { app } from '../../app-state.svelte';
  import { adminErrorText } from '../../admin-api';
  import { listAdminSessions, revokeAdminSession } from '../../admin-control';
  import { revokeAdminAccountSessions } from '../../admin-accounts';
  import type { AdminSession } from '../../client-api.generated';

  interface SessionGroup {
    accountId: string;
    username: string;
    sessions: AdminSession[];
  }

  let sessions = $state<AdminSession[]>([]);
  let loading = $state(true);
  let loadError = $state('');
  let actionError = $state('');
  let notice = $state('');
  let busyId = $state<string | null>(null);

  const canRevokeSessions = $derived(app.session?.account.permissions.includes('sessions.revoke') ?? false);

  const sessionGroups = $derived.by(() => {
    const groups = new Map<string, SessionGroup>();
    for (const session of sessions) {
      const group = groups.get(session.account_id) ?? {
        accountId: session.account_id,
        username: session.username,
        sessions: []
      };
      group.sessions.push(session);
      groups.set(session.account_id, group);
    }
    return [...groups.values()].sort((left, right) => left.username.localeCompare(right.username));
  });

  onMount(() => { void loadSessions(); });

  async function loadSessions(): Promise<void> {
    loading = true;
    loadError = '';
    try {
      sessions = (await listAdminSessions()).sessions;
    } catch (cause) {
      loadError = adminErrorText(cause, 'Sessions could not be loaded.');
    } finally {
      loading = false;
    }
  }

  async function revokeOne(session: AdminSession): Promise<void> {
    if (busyId) return;
    busyId = session.id;
    actionError = '';
    notice = '';
    try {
      const response = await revokeAdminSession(session.id);
      sessions = sessions.filter(item => item.id !== session.id);
      notice = response.revoked
        ? 'Session revoked for ' + session.username + '.'
        : 'That session was no longer active.';
    } catch (cause) {
      actionError = adminErrorText(cause, 'The session could not be revoked.');
    } finally {
      busyId = null;
    }
  }

  async function revokeAll(group: SessionGroup): Promise<void> {
    if (busyId) return;
    const currentCount = group.sessions.length;
    if (!window.confirm('Revoke all ' + currentCount + ' session(s) for ' + group.username + '? This may include your current session.')) return;
    busyId = group.accountId;
    actionError = '';
    notice = '';
    try {
      const response = await revokeAdminAccountSessions(group.accountId);
      sessions = sessions.filter(item => item.account_id !== group.accountId);
      notice = response.revoked_count + ' session(s) revoked for ' + group.username + '.';
    } catch (cause) {
      actionError = adminErrorText(cause, 'The account sessions could not be revoked.');
    } finally {
      busyId = null;
    }
  }

  function formatTime(value: number): string {
    return new Date(value).toLocaleString();
  }
</script>

<section class="admin-sessions-page" aria-labelledby="admin-sessions-heading">
  <header class="admin-tab-header">
    <div>
      <h2 id="admin-sessions-heading">Sessions</h2>
      <p>Review live session metadata and revoke one session or all sessions for an account.</p>
    </div>
    <button class="btn btn--secondary" type="button" disabled={loading || busyId !== null} onclick={() => void loadSessions()}>
      {loading ? 'Refreshing…' : 'Refresh sessions'}
    </button>
  </header>

  {#if actionError}<p class="admin-sessions-error" role="alert">{actionError}</p>{/if}
  {#if notice}<p role="status" aria-live="polite">{notice}</p>{/if}
  {#if loading && sessions.length === 0}<p role="status" aria-live="polite">Loading sessions…</p>{/if}
  {#if loadError}
    <section class="card admin-sessions-error-card" role="alert">
      <p>{loadError}</p>
      <button class="btn btn--secondary" type="button" disabled={loading} onclick={() => void loadSessions()}>Try again</button>
    </section>
  {/if}
  {#if sessions.length === 0 && !loading && !loadError}
    <section class="card admin-sessions-empty">
      <h3>No live sessions</h3>
      <p>There are no active account sessions to display.</p>
    </section>
  {:else if sessions.length > 0}
    <div class="admin-session-groups">
      {#each sessionGroups as group (group.accountId)}
        <section class="card admin-session-account" aria-labelledby={'session-account-' + group.accountId}>
          <header class="admin-session-account-header">
            <div>
              <h3 id={'session-account-' + group.accountId}>{group.username}</h3>
              <p>{group.sessions.length} live {group.sessions.length === 1 ? 'session' : 'sessions'}</p>
            </div>
            <button class="btn btn--secondary" type="button" disabled={busyId !== null || !canRevokeSessions} onclick={() => void revokeAll(group)}>
              {busyId === group.accountId ? 'Revoking…' : 'Revoke all for ' + group.username}
            </button>
          </header>
          <div class="admin-sessions-table-scroll">
            <table>
              <thead>
                <tr>
                  <th scope="col">Device</th>
                  <th scope="col">Source address</th>
                  <th scope="col">Last seen</th>
                  <th scope="col">Expiry</th>
                  <th scope="col">Actions</th>
                </tr>
              </thead>
              <tbody>
                {#each group.sessions as session (session.id)}
                  <tr class:admin-current-session={session.current}>
                    <td>
                      {session.user_agent || 'Unknown device'}
                      {#if session.current}<span class="admin-current-badge">Current session</span>{/if}
                    </td>
                    <td>{session.source_addr || '—'}</td>
                    <td>{formatTime(session.last_seen_at_ms)}</td>
                    <td>{formatTime(session.expires_at_ms)}</td>
                    <td>
                      <button class="btn btn--secondary btn--sm" type="button" disabled={busyId !== null || !canRevokeSessions} onclick={() => void revokeOne(session)}>
                        {busyId === session.id ? 'Revoking…' : 'Revoke session'}
                      </button>
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        </section>
      {/each}
    </div>
  {/if}
</section>

<style>
  .admin-sessions-page { display: grid; gap: 1rem; }
  .admin-tab-header, .admin-session-account-header { display: flex; align-items: flex-start; justify-content: space-between; gap: 1rem; flex-wrap: wrap; }
  .admin-tab-header h2, .admin-session-account h3, .admin-sessions-empty h3 { margin: 0; }
  .admin-tab-header p, .admin-session-account-header p, .admin-sessions-empty p { margin: .35rem 0 0; color: var(--muted); }
  .admin-session-groups { display: grid; gap: 1rem; }
  .admin-session-account { display: grid; gap: 1rem; }
  .admin-sessions-table-scroll { min-width: 0; overflow-x: auto; }
  table { width: 100%; border-collapse: collapse; text-align: left; }
  th, td { padding: .65rem .75rem; border-top: 1px solid var(--border); vertical-align: top; }
  thead th { border-top: 0; color: var(--muted); font-size: var(--fs-base); font-weight: 600; }
  .admin-current-session { background: color-mix(in srgb, var(--accent) 8%, transparent); }
  .admin-current-badge { display: inline-block; margin-left: .5rem; padding: .15rem .4rem; border: 1px solid var(--border); border-radius: 1rem; font-size: var(--fs-md); white-space: nowrap; }
  .admin-sessions-error, .admin-sessions-error-card { color: var(--danger, #a32d2d); }
  .admin-sessions-error-card { display: flex; align-items: center; justify-content: space-between; gap: 1rem; }
  .admin-sessions-error-card p { margin: 0; }
  .admin-sessions-empty { display: grid; gap: .5rem; }
  @media (max-width: 640px) { .admin-sessions-error-card { align-items: flex-start; flex-direction: column; } }
</style>
