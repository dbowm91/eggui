<script lang="ts">
  import { onMount } from 'svelte';
  import { app } from '../../app-state.svelte';
  import { adminErrorText } from '../../admin-api';
  import {
    addAdminProviderGrant,
    createAdminGlobalProvider,
    getAdminAccountQuota,
    listAdminGlobalProviders,
    revokeAdminProviderGrant,
    setAdminAccountQuota,
    setAdminGlobalProviderEnabled,
    updateAdminGlobalProvider
  } from '../../admin-providers';
  import type { AccountQuota, AdminGlobalProvider, GlobalProviderInput } from '../../admin-providers';

  interface GrantDraft {
    subject_type: 'account' | 'role';
    subject_id: string;
  }

  const canRead = $derived(app.session?.account.permissions.includes('providers.global.read') ?? false);
  const canWrite = $derived(app.session?.account.permissions.includes('providers.global.write') ?? false);
  let providers = $state<AdminGlobalProvider[]>([]);
  let loading = $state(true);
  let busy = $state(false);
  let loadError = $state('');
  let actionError = $state('');
  let notice = $state('');
  let editingId = $state<string | null>(null);
  let grantDrafts = $state<Record<string, GrantDraft>>({});
  let providerDraft = $state<GlobalProviderInput>(emptyProvider());
  let quotaAccountId = $state('');
  let quotaDraft = $state<Omit<AccountQuota, 'account_id'>>({
    global_daily_token_budget: null,
    storage_bytes: null,
    coding_workspaces: null
  });
  let quotaLoaded = $state(false);
  /** The account whose quota is loaded; saves always target this snapshot. */
  let quotaTargetId = $state('');
  const quotaMatchesInput = $derived(quotaLoaded && quotaAccountId.trim() === quotaTargetId);

  onMount(() => {
    if (canRead) void loadProviders();
    else loading = false;
  });

  function emptyProvider(): GlobalProviderInput {
    return {
      name: '', kind: 'openai-compatible', base_url: '', discovery_url: null,
      api_key: '', api_key_env: '', clear_credentials: false, clear_discovery_url: false
    };
  }

  async function loadProviders(): Promise<void> {
    loading = true;
    loadError = '';
    try {
      providers = (await listAdminGlobalProviders()).providers;
    } catch (cause) {
      loadError = adminErrorText(cause, 'Global providers could not be loaded.');
    } finally {
      loading = false;
    }
  }

  function editProvider(provider: AdminGlobalProvider): void {
    editingId = provider.id;
    providerDraft = {
      name: provider.name, kind: provider.kind, base_url: provider.base_url,
      discovery_url: provider.discovery_url, api_key: '', api_key_env: '',
      clear_credentials: false, clear_discovery_url: false
    };
    actionError = '';
    notice = '';
  }

  function cancelEdit(): void {
    editingId = null;
    providerDraft = emptyProvider();
  }

  async function saveProvider(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (busy || !canWrite) return;
    busy = true;
    actionError = '';
    notice = '';
    const input: GlobalProviderInput = {
      ...providerDraft,
      name: providerDraft.name.trim(),
      kind: providerDraft.kind.trim(),
      base_url: providerDraft.base_url.trim(),
      discovery_url: providerDraft.discovery_url?.trim() || null,
      api_key: providerDraft.api_key?.trim() || undefined,
      api_key_env: providerDraft.api_key_env?.trim() || undefined
    };
    try {
      if (editingId) {
        await updateAdminGlobalProvider(editingId, input);
        notice = 'Global provider updated.';
      } else {
        await createAdminGlobalProvider(input);
        notice = 'Global provider created.';
      }
      cancelEdit();
      await loadProviders();
    } catch (cause) {
      actionError = adminErrorText(cause, 'The global provider could not be saved.');
    } finally {
      busy = false;
    }
  }

  function grantDraftFor(providerId: string): GrantDraft {
    return grantDrafts[providerId] ?? { subject_type: 'account', subject_id: '' };
  }

  function updateGrantDraft(providerId: string, draft: GrantDraft): void {
    grantDrafts = { ...grantDrafts, [providerId]: draft };
  }

  async function grantProvider(providerId: string, event: SubmitEvent): Promise<void> {
    event.preventDefault();
    const draft = grantDraftFor(providerId);
    if (busy || !canWrite || !draft.subject_id.trim()) return;
    busy = true;
    actionError = '';
    notice = '';
    try {
      await addAdminProviderGrant(providerId, { ...draft, subject_id: draft.subject_id.trim() });
      notice = 'Provider grant added.';
      updateGrantDraft(providerId, { ...draft, subject_id: '' });
      await loadProviders();
    } catch (cause) {
      actionError = adminErrorText(cause, 'The grant could not be added.');
    } finally {
      busy = false;
    }
  }

  async function revokeGrant(provider: AdminGlobalProvider, grantId: string): Promise<void> {
    if (busy || !canWrite) return;
    busy = true;
    actionError = '';
    notice = '';
    try {
      await revokeAdminProviderGrant(provider.id, grantId);
      notice = 'Provider grant revoked.';
      await loadProviders();
    } catch (cause) {
      actionError = adminErrorText(cause, 'The grant could not be revoked.');
    } finally {
      busy = false;
    }
  }

  async function toggleProvider(provider: AdminGlobalProvider): Promise<void> {
    if (busy || !canWrite) return;
    busy = true;
    actionError = '';
    notice = '';
    try {
      await setAdminGlobalProviderEnabled(provider.id, !provider.enabled);
      notice = provider.enabled ? 'Global provider disabled.' : 'Global provider enabled.';
      await loadProviders();
    } catch (cause) {
      actionError = adminErrorText(cause, 'The provider state could not be changed.');
    } finally {
      busy = false;
    }
  }

  async function loadQuota(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    const accountId = quotaAccountId.trim();
    if (busy || !accountId) return;
    busy = true;
    actionError = '';
    notice = '';
    // A load never keeps the previous account's form or target visible.
    quotaLoaded = false;
    quotaTargetId = '';
    try {
      const quota = await getAdminAccountQuota(accountId);
      quotaDraft = {
        global_daily_token_budget: quota.global_daily_token_budget,
        storage_bytes: quota.storage_bytes,
        coding_workspaces: quota.coding_workspaces
      };
      quotaTargetId = accountId;
      quotaLoaded = true;
    } catch (cause) {
      actionError = adminErrorText(cause, 'The account quota could not be loaded.');
    } finally {
      busy = false;
    }
  }

  async function saveQuota(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    // Save to the account that was loaded, never to whatever the input says now.
    const accountId = quotaTargetId;
    if (busy || !canWrite || !accountId || !quotaLoaded) return;
    if (quotaAccountId.trim() !== accountId) return;
    busy = true;
    actionError = '';
    notice = '';
    try {
      await setAdminAccountQuota(accountId, quotaDraft);
      notice = 'Account quotas updated.';
    } catch (cause) {
      actionError = adminErrorText(cause, 'The account quota could not be saved.');
    } finally {
      busy = false;
    }
  }
</script>

<section class="admin-section" aria-labelledby="admin-providers-heading">
  <div>
    <h2 id="admin-providers-heading">Global providers</h2>
    <p>Register shared model providers, grant access by account or role, and set account limits. Secrets are write-only.</p>
  </div>

  {#if !canRead}
    <p role="alert">This session needs <code>providers.global.read</code> to view provider settings.</p>
  {:else}
    {#if loadError}<p role="alert">{loadError}</p>{/if}
    {#if actionError}<p role="alert">{actionError}</p>{/if}
    {#if notice}<p role="status">{notice}</p>{/if}

    {#if canWrite}
      <form onsubmit={saveProvider}>
        <h3>{editingId ? 'Edit global provider' : 'Add global provider'}</h3>
        <label>Name <input required bind:value={providerDraft.name} disabled={busy} /></label>
        <label>Provider type <input required bind:value={providerDraft.kind} disabled={busy} /></label>
        <label>Base URL <input required type="url" bind:value={providerDraft.base_url} disabled={busy} /></label>
        <label>Model discovery URL <input type="url" bind:value={providerDraft.discovery_url} disabled={busy} /></label>
        <label>API key <input type="password" autocomplete="new-password" bind:value={providerDraft.api_key} disabled={busy} /></label>
        <label>API key environment variable <input bind:value={providerDraft.api_key_env} disabled={busy} /></label>
        <label><input type="checkbox" bind:checked={providerDraft.clear_credentials} disabled={busy} /> Clear stored credentials</label>
        <label><input type="checkbox" bind:checked={providerDraft.clear_discovery_url} disabled={busy} /> Clear model discovery URL</label>
        <button type="submit" disabled={busy}>{editingId ? 'Save provider' : 'Create provider'}</button>
        {#if editingId}<button type="button" disabled={busy} onclick={cancelEdit}>Cancel</button>{/if}
      </form>
    {/if}

    {#if loading}
      <p>Loading providers…</p>
    {:else if providers.length === 0}
      <p>No global providers configured.</p>
    {:else}
      <ul>
        {#each providers as provider (provider.id)}
          <li>
            <h3>{provider.name} {provider.enabled ? '' : '(disabled)'}</h3>
            <p>{provider.kind} · {provider.base_url} · {provider.authentication_configured ? 'Credentials configured' : 'No credentials configured'}</p>
            <p>Grants</p>
            {#if provider.grants.length === 0}<p>No accounts or roles granted.</p>{/if}
            <ul>
              {#each provider.grants as grant (grant.id)}
                <li>{grant.subject_type}: {grant.subject_id}
                  {#if canWrite}<button type="button" disabled={busy} onclick={() => void revokeGrant(provider, grant.id)}>Revoke</button>{/if}
                </li>
              {/each}
            </ul>
            {#if canWrite}
              <form onsubmit={(event) => grantProvider(provider.id, event)}>
                <label>Grant type
                  <select value={grantDraftFor(provider.id).subject_type} disabled={busy}
                    onchange={(event) => updateGrantDraft(provider.id, { ...grantDraftFor(provider.id), subject_type: event.currentTarget.value as 'account' | 'role' })}>
                    <option value="account">Account</option><option value="role">Role</option>
                  </select>
                </label>
                <label>Account or role ID
                  <input required value={grantDraftFor(provider.id).subject_id} disabled={busy}
                    oninput={(event) => updateGrantDraft(provider.id, { ...grantDraftFor(provider.id), subject_id: event.currentTarget.value })} />
                </label>
                <button type="submit" disabled={busy}>Grant access</button>
              </form>
              <button type="button" disabled={busy} onclick={() => editProvider(provider)}>Edit</button>
              <button type="button" disabled={busy} onclick={() => void toggleProvider(provider)}>{provider.enabled ? 'Disable' : 'Enable'}</button>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}

    <form onsubmit={loadQuota}>
      <h3>Account quotas</h3>
      <label>Account ID <input required bind:value={quotaAccountId} disabled={busy} /></label>
      <button type="submit" disabled={busy}>Load quota</button>
    </form>
    {#if quotaLoaded}
      <p class="hint" data-quota-target={quotaTargetId}>
        Loaded quota for account <code>{quotaTargetId}</code>.
        {#if !quotaMatchesInput}
          The Account ID changed — load quota again before saving.
        {/if}
      </p>
    {/if}
    {#if quotaMatchesInput && canWrite}
      <form onsubmit={saveQuota}>
        <label>Global daily token budget <input type="number" min="0" bind:value={quotaDraft.global_daily_token_budget} disabled={busy} /></label>
        <label>Storage bytes <input type="number" min="0" bind:value={quotaDraft.storage_bytes} disabled={busy} /></label>
        <label>Coding workspaces <input type="number" min="0" bind:value={quotaDraft.coding_workspaces} disabled={busy} /></label>
        <p>Leave a value blank for no limit.</p>
        <button type="submit" disabled={busy}>Save quotas</button>
      </form>
    {/if}
  {/if}
</section>
