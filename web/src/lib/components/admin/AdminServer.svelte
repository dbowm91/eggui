<script lang="ts">
  import { onMount } from 'svelte';
  import { app } from '../../app-state.svelte';
  import { adminErrorText } from '../../admin-api';
  import { getAdminServerSettings, updateAdminServerSettings } from '../../admin-control';
  import type { AdminServerSettings, UpdateAdminServerSettingsRequest } from '../../client-api.generated';

  const registrationPolicies = [
    { value: 'closed', label: 'Closed' },
    { value: 'invite_only', label: 'Invite only' },
    { value: 'open', label: 'Open' }
  ] as const;

  let settings = $state<AdminServerSettings | null>(null);
  let publicUrlDraft = $state('');
  let registrationPolicyDraft = $state('closed');
  let accountRequestsDraft = $state(600);
  let accountBurstDraft = $state(60);
  let addressRequestsDraft = $state(600);
  let addressBurstDraft = $state(60);
  let sseStreamsDraft = $state(8);
  let loading = $state(true);
  let loadError = $state('');
  let actionError = $state('');
  let notice = $state('');
  let saving = $state(false);

  const canManageServer = $derived(app.session?.account.permissions.includes('server.manage') ?? false);
  const publicUrlConfigured = $derived(Boolean(settings?.public_url));

  onMount(() => { void loadSettings(); });

  async function loadSettings(): Promise<void> {
    loading = true;
    loadError = '';
    try {
      settings = await getAdminServerSettings();
      publicUrlDraft = settings.public_url ?? '';
      registrationPolicyDraft = settings.registration_policy;
      accountRequestsDraft = settings.account_requests_per_minute;
      accountBurstDraft = settings.account_burst;
      addressRequestsDraft = settings.address_requests_per_minute;
      addressBurstDraft = settings.address_burst;
      sseStreamsDraft = settings.max_sse_streams_per_account;
    } catch (cause) {
      loadError = adminErrorText(cause, 'Server settings could not be loaded.');
    } finally {
      loading = false;
    }
  }

  async function saveSettings(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (!settings || saving || !canManageServer) return;
    const normalizedUrl = publicUrlDraft.trim();
    const input: UpdateAdminServerSettingsRequest = {
      public_url: normalizedUrl !== (settings.public_url ?? '') ? normalizedUrl : null,
      registration_policy: registrationPolicyDraft !== settings.registration_policy ? registrationPolicyDraft : null,
      account_requests_per_minute: accountRequestsDraft !== settings.account_requests_per_minute ? accountRequestsDraft : null,
      account_burst: accountBurstDraft !== settings.account_burst ? accountBurstDraft : null,
      address_requests_per_minute: addressRequestsDraft !== settings.address_requests_per_minute ? addressRequestsDraft : null,
      address_burst: addressBurstDraft !== settings.address_burst ? addressBurstDraft : null,
      max_sse_streams_per_account: sseStreamsDraft !== settings.max_sse_streams_per_account ? sseStreamsDraft : null
    };
    if (input.public_url === null && input.registration_policy === null &&
      input.account_requests_per_minute === null && input.account_burst === null &&
      input.address_requests_per_minute === null && input.address_burst === null &&
      input.max_sse_streams_per_account === null) {
      notice = 'No changes to save.';
      actionError = '';
      return;
    }

    saving = true;
    actionError = '';
    notice = '';
    try {
      await updateAdminServerSettings(input);
      notice = 'Server settings updated.';
      await loadSettings();
    } catch (cause) {
      actionError = adminErrorText(cause, 'Server settings could not be updated.');
    } finally {
      saving = false;
    }
  }
</script>

<section class="admin-server-page" aria-labelledby="admin-server-heading">
  <header class="admin-tab-header">
    <div>
      <h2 id="admin-server-heading">Server</h2>
      <p>Public endpoint, registration policy and control-plane version.</p>
    </div>
    <button class="btn btn--secondary" type="button" disabled={loading || saving} onclick={() => void loadSettings()}>
      {loading ? 'Refreshing…' : 'Refresh server settings'}
    </button>
  </header>

  {#if actionError}<p class="admin-server-error" role="alert">{actionError}</p>{/if}
  {#if notice}<p role="status" aria-live="polite">{notice}</p>{/if}
  {#if loading && !settings}<p role="status" aria-live="polite">Loading server settings…</p>{/if}
  {#if loadError}
    <section class="card admin-server-error-card" role="alert">
      <p>{loadError}</p>
      <button class="btn btn--secondary" type="button" disabled={loading} onclick={() => void loadSettings()}>Try again</button>
    </section>
  {/if}
  {#if settings}
    <section class="card admin-server-details" aria-labelledby="admin-server-details-heading">
      <h3 id="admin-server-details-heading">Server settings</h3>
      {#if !publicUrlConfigured}
        <p class="admin-server-empty">No public URL is configured.</p>
      {/if}
      {#if canManageServer}
        <form class="admin-server-form" onsubmit={saveSettings}>
          <label class="field">
            <span>Public URL</span>
            <input class="input" type="text" name="public_url" autocomplete="url" bind:value={publicUrlDraft} placeholder="https://example.com" />
            <small>Leave empty to clear the configured URL. The server validates the value.</small>
          </label>
          <label class="field">
            <span>Registration policy</span>
            <select class="input" name="registration_policy" bind:value={registrationPolicyDraft}>
              {#each registrationPolicies as policy (policy.value)}
                <option value={policy.value}>{policy.label}</option>
              {/each}
            </select>
          </label>
          <fieldset class="admin-server-limits">
            <legend>Request and stream budgets</legend>
            <label class="field">
              <span>Per-account API requests per minute</span>
              <input class="input" type="number" name="account_requests_per_minute" min={1} max={60000} step={1} bind:value={accountRequestsDraft} />
            </label>
            <label class="field">
              <span>Per-account API burst</span>
              <input class="input" type="number" name="account_burst" min={1} max={10000} step={1} bind:value={accountBurstDraft} />
            </label>
            <label class="field">
              <span>Per-address API requests per minute</span>
              <input class="input" type="number" name="address_requests_per_minute" min={1} max={60000} step={1} bind:value={addressRequestsDraft} />
            </label>
            <label class="field">
              <span>Per-address API burst</span>
              <input class="input" type="number" name="address_burst" min={1} max={10000} step={1} bind:value={addressBurstDraft} />
            </label>
            <label class="field">
              <span>Concurrent SSE streams per account</span>
              <input class="input" type="number" name="max_sse_streams_per_account" min={1} max={128} step={1} bind:value={sseStreamsDraft} />
            </label>
            <p>Allowed: 1–60000 requests/minute, bursts 1–10000, and 1–128 streams.</p>
          </fieldset>
          <div class="admin-server-schema">
            <span>Control-plane schema version</span>
            <strong>{settings.control_schema_version}</strong>
          </div>
          <button class="btn btn--primary" type="submit" disabled={saving || loading}>
            {saving ? 'Saving…' : 'Save server settings'}
          </button>
        </form>
      {:else}
        <dl class="admin-server-readonly">
          <div><dt>Public URL</dt><dd>{settings.public_url || 'Not configured'}</dd></div>
          <div><dt>Registration policy</dt><dd>{settings.registration_policy}</dd></div>
          <div><dt>Per-account API budget</dt><dd>{settings.account_requests_per_minute}/min, burst {settings.account_burst}</dd></div>
          <div><dt>Per-address API budget</dt><dd>{settings.address_requests_per_minute}/min, burst {settings.address_burst}</dd></div>
          <div><dt>Concurrent SSE streams per account</dt><dd>{settings.max_sse_streams_per_account}</dd></div>
          <div><dt>Control-plane schema version</dt><dd>{settings.control_schema_version}</dd></div>
        </dl>
        <p class="admin-server-permission-note">Editing requires the server.manage permission.</p>
      {/if}
    </section>
  {/if}
</section>

<style>
  .admin-server-page { display: grid; gap: 1rem; }
  .admin-tab-header { display: flex; align-items: flex-start; justify-content: space-between; gap: 1rem; flex-wrap: wrap; }
  .admin-tab-header h2, .admin-server-details h3 { margin: 0; }
  .admin-tab-header p, .admin-server-empty, .admin-server-permission-note { margin: .35rem 0 0; color: var(--muted); }
  .admin-server-details { display: grid; gap: 1rem; }
  .admin-server-form { display: grid; gap: 1rem; max-width: 44rem; }
  .admin-server-limits { display: grid; grid-template-columns: repeat(auto-fit, minmax(14rem, 1fr)); gap: .75rem 1rem; margin: 0; padding: 1rem; border: 1px solid var(--border, #ccc); border-radius: .5rem; }
  .admin-server-limits legend { padding: 0 .35rem; font-weight: 600; }
  .admin-server-limits > p { grid-column: 1 / -1; margin: 0; color: var(--muted); }
  .admin-server-form small { display: block; margin-top: .35rem; color: var(--muted); }
  .admin-server-schema { display: flex; justify-content: space-between; gap: 1rem; max-width: 26rem; }
  .admin-server-readonly { display: grid; gap: .75rem; margin: 0; }
  .admin-server-readonly > div { display: grid; grid-template-columns: minmax(12rem, 1fr) 2fr; gap: 1rem; }
  .admin-server-readonly dt { color: var(--muted); }
  .admin-server-readonly dd { margin: 0; overflow-wrap: anywhere; }
  .admin-server-error, .admin-server-error-card { color: var(--danger, #a32d2d); }
  .admin-server-error-card { display: flex; align-items: center; justify-content: space-between; gap: 1rem; }
  .admin-server-error-card p { margin: 0; }
  @media (max-width: 640px) { .admin-server-error-card { align-items: flex-start; flex-direction: column; } .admin-server-readonly > div { grid-template-columns: 1fr; gap: .25rem; } }
</style>
