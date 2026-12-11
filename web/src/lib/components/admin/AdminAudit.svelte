<script lang="ts">
  import { onMount } from 'svelte';
  import { adminErrorText } from '../../admin-api';
  import { listAdminAudit, type AdminAuditFilters } from '../../admin-control';
  import type { AdminAuditRow } from '../../client-api.generated';

  let rows = $state<AdminAuditRow[]>([]);
  let actionDraft = $state('');
  let actorDraft = $state('');
  let sinceDraft = $state('');
  let limitDraft = $state('100');
  let appliedFilters = $state<AdminAuditFilters>({ limit: 100 });
  let loading = $state(true);
  let loadError = $state('');

  onMount(() => { void loadAudit({ limit: 100 }); });

  async function loadAudit(filters: AdminAuditFilters = appliedFilters): Promise<void> {
    loading = true;
    loadError = '';
    appliedFilters = filters;
    try {
      rows = (await listAdminAudit(filters)).rows;
    } catch (cause) {
      loadError = adminErrorText(cause, 'Audit records could not be loaded.');
    } finally {
      loading = false;
    }
  }

  function applyFilters(event: SubmitEvent): void {
    event.preventDefault();
    const filters: AdminAuditFilters = { limit: Number(limitDraft) };
    if (actionDraft.trim()) filters.action = actionDraft.trim();
    if (actorDraft.trim()) filters.actor = actorDraft.trim();
    if (sinceDraft) {
      const since = new Date(sinceDraft).getTime();
      if (Number.isFinite(since)) filters.since = since;
    }
    void loadAudit(filters);
  }

  function clearFilters(): void {
    actionDraft = '';
    actorDraft = '';
    sinceDraft = '';
    limitDraft = '100';
    void loadAudit({ limit: 100 });
  }

  function formatTime(value: number): string {
    return new Date(value).toLocaleString();
  }
</script>

<section class="admin-audit-page" aria-labelledby="admin-audit-heading">
  <header class="admin-tab-header">
    <div>
      <h2 id="admin-audit-heading">Audit</h2>
      <p>Metadata-only administrative events. Results are bounded to at most 500 rows.</p>
    </div>
    <button class="btn btn--secondary" type="button" disabled={loading} onclick={() => void loadAudit()}>
      {loading ? 'Refreshing…' : 'Refresh audit'}
    </button>
  </header>

  <form class="card admin-audit-filters" onsubmit={applyFilters}>
    <label class="field">
      <span>Action</span>
      <input class="input" name="action" autocomplete="off" bind:value={actionDraft} placeholder="Any action" />
    </label>
    <label class="field">
      <span>Actor account ID</span>
      <input class="input" name="actor" autocomplete="off" bind:value={actorDraft} placeholder="Any actor" />
    </label>
    <label class="field">
      <span>From time</span>
      <input class="input" type="datetime-local" name="since" bind:value={sinceDraft} />
    </label>
    <label class="field">
      <span>Maximum rows</span>
      <select class="input" name="limit" bind:value={limitDraft}>
        <option value="100">100</option>
        <option value="250">250</option>
        <option value="500">500</option>
      </select>
    </label>
    <div class="admin-audit-filter-actions">
      <button class="btn btn--primary" type="submit" disabled={loading}>Apply filters</button>
      <button class="btn btn--secondary" type="button" disabled={loading} onclick={clearFilters}>Clear</button>
    </div>
  </form>

  {#if loading && rows.length === 0}<p role="status" aria-live="polite">Loading audit records…</p>{/if}
  {#if loadError}
    <section class="card admin-audit-error-card" role="alert">
      <p>{loadError}</p>
      <button class="btn btn--secondary" type="button" disabled={loading} onclick={() => void loadAudit()}>Try again</button>
    </section>
  {/if}
  {#if rows.length === 0 && !loading && !loadError}
    <section class="card admin-audit-empty">
      <h3>No matching audit records</h3>
      <p>Try a different action, actor or start time.</p>
    </section>
  {:else if rows.length > 0}
    <section class="card admin-audit-results" aria-labelledby="admin-audit-results-heading">
      <header>
        <h3 id="admin-audit-results-heading">Audit records</h3>
        <p>{rows.length} returned · at most {appliedFilters.limit ?? 100}</p>
      </header>
      <div class="admin-audit-table-scroll">
        <table>
          <thead>
            <tr>
              <th scope="col">Actor</th>
              <th scope="col">Action</th>
              <th scope="col">Target</th>
              <th scope="col">Result</th>
              <th scope="col">Time</th>
              <th scope="col">Source address</th>
            </tr>
          </thead>
          <tbody>
            {#each rows as row (row.id)}
              <tr>
                <td>{row.actor_account_id || 'System'}</td>
                <td>{row.action}</td>
                <td>{row.target || '—'}</td>
                <td>{row.result}</td>
                <td>{formatTime(row.created_at_ms)}</td>
                <td>{row.source_addr || '—'}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    </section>
  {/if}
</section>

<style>
  .admin-audit-page { display: grid; gap: 1rem; }
  .admin-tab-header, .admin-audit-results header { display: flex; align-items: flex-start; justify-content: space-between; gap: 1rem; flex-wrap: wrap; }
  .admin-tab-header h2, .admin-audit-results h3, .admin-audit-empty h3 { margin: 0; }
  .admin-tab-header p, .admin-audit-results p, .admin-audit-empty p { margin: .35rem 0 0; color: var(--muted); }
  .admin-audit-filters { display: grid; grid-template-columns: repeat(auto-fit, minmax(11rem, 1fr)); align-items: end; gap: .75rem; }
  .admin-audit-filter-actions { display: flex; gap: .5rem; flex-wrap: wrap; }
  .admin-audit-table-scroll { min-width: 0; overflow-x: auto; }
  table { width: 100%; border-collapse: collapse; text-align: left; }
  th, td { padding: .65rem .75rem; border-top: 1px solid var(--border); vertical-align: top; }
  thead th { border-top: 0; color: var(--muted); font-size: var(--fs-base); font-weight: 600; }
  .admin-audit-results { display: grid; gap: .75rem; }
  .admin-audit-results header p { white-space: nowrap; }
  .admin-audit-error-card { display: flex; align-items: center; justify-content: space-between; gap: 1rem; color: var(--danger, #a32d2d); }
  .admin-audit-error-card p { margin: 0; }
  .admin-audit-empty { display: grid; gap: .5rem; }
  @media (max-width: 640px) { .admin-audit-error-card { align-items: flex-start; flex-direction: column; } }
</style>
