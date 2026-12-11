<script lang="ts">
  import { onMount } from 'svelte';
  import { botCapabilityPolicy, setBotCapabilityPolicy } from '../../api';
  import {
    explanationFor,
    mergePolicyEntries,
    optimisticPolicyMode,
    POLICY_MODES,
    type CapabilityPolicyEntry,
    type ExistingCapability,
    type PolicyMode
  } from '../../bot-capability-policy';

  /**
   * Props contract: botId identifies the bot; capabilities is the parent's
   * existing, already-loaded list mapped to canonical capability,
   * capability_class and granted fields. This panel fetches the policy rows
   * itself, because the policy is the server's answer, not the client's.
   */
  export let botId: string;
  export let capabilities: ExistingCapability[] = [];

  let entries: CapabilityPolicyEntry[] = [];
  let loading = true;
  let busy = '';
  let error = '';
  let notice = '';

  function modeOf(entry: CapabilityPolicyEntry): PolicyMode {
    return (POLICY_MODES as readonly string[]).includes(entry.mode)
      ? (entry.mode as PolicyMode)
      : 'ask';
  }

  async function loadPolicy() {
    loading = true;
    error = '';
    try {
      const response = await botCapabilityPolicy(botId);
      entries = mergePolicyEntries(capabilities ?? [], response.capabilities ?? []);
    } catch (cause) {
      error = cause instanceof Error ? cause.message : 'Could not load the capability policy.';
    } finally {
      loading = false;
    }
  }

  async function changeMode(entry: CapabilityPolicyEntry, mode: PolicyMode) {
    if (busy || !entry.granted || (mode === 'allow' && !entry.allow_available)) return;
    const previous = entries;
    entries = optimisticPolicyMode(entries, entry.capability, mode);
    busy = entry.capability;
    error = '';
    notice = '';
    try {
      const response = await setBotCapabilityPolicy(botId, entry.capability, mode);
      if (Array.isArray(response.capabilities)) {
        entries = mergePolicyEntries(capabilities ?? [], response.capabilities);
      }
      notice = entry.capability + ': ' + explanationFor(mode);
    } catch (cause) {
      entries = previous;
      error = cause instanceof Error ? cause.message : 'The capability policy change failed.';
    } finally {
      busy = '';
    }
  }

  onMount(() => { void loadPolicy(); });
</script>

<section class="capability-policy" aria-labelledby="capability-policy-title">
  <header>
    <div>
      <h4 id="capability-policy-title">Capability policy</h4>
      <p>A policy never grants a capability. A third-leg action still needs its one-time approval, even under allow.</p>
    </div>
    <button type="button" class="refresh" disabled={loading} onclick={() => void loadPolicy()}>Refresh</button>
  </header>
  {#if loading}<p class="status">Loading the capability policy…</p>{/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#if notice}<p class="status" role="status">{notice}</p>{/if}
  {#if !loading && !entries.length}<p class="status">No bot capabilities to configure yet.</p>{/if}
  <ul>
    {#each entries as entry (entry.capability)}
      <li class="policy-row">
        <div class="row-info">
          <strong>{entry.capability}</strong>
          <span class="metadata">Class: {entry.capability_class} · {entry.granted ? 'Granted' : 'Not granted (blocked)'}</span>
          <p>{explanationFor(modeOf(entry))}</p>
          {#if !entry.allow_available}
            <p class="allow-reason">Allow unavailable: {entry.allow_disabled_reason ?? 'This capability is not confirmed as a low-risk read-only action.'}</p>
          {/if}
        </div>
        <div class="segments" role="group" aria-label={'Policy for ' + entry.capability}>
          {#each POLICY_MODES as mode}
            <button
              type="button"
              class:active={modeOf(entry) === mode}
              aria-pressed={modeOf(entry) === mode}
              disabled={busy !== '' || !entry.granted || (mode === 'allow' && !entry.allow_available)}
              onclick={() => void changeMode(entry, mode)}
            >{mode}</button>
          {/each}
        </div>
      </li>
    {/each}
  </ul>
</section>

<style>
  .capability-policy { display: grid; gap: 10px; border: 1px solid var(--border); border-radius: var(--radius-md); padding: 10px 12px; }
  header, .policy-row { display: flex; align-items: flex-start; justify-content: space-between; gap: 12px; }
  h4, p { margin: 0; }
  h4 { font-size: var(--fs-lg); }
  header p, .status, .metadata, .row-info p { color: var(--muted); font-size: var(--fs-md); }
  header p { margin-top: 4px; }
  ul { display: grid; gap: 8px; margin: 0; padding: 0; list-style: none; }
  .policy-row { border-top: 1px solid var(--border); padding-top: 10px; }
  .row-info { display: grid; gap: 4px; min-width: 0; }
  .row-info strong { overflow-wrap: anywhere; font-size: var(--fs-base); }
  .allow-reason { color: var(--warning, #875e00); }
  .segments { display: inline-flex; flex: 0 0 auto; overflow: hidden; border: 1px solid var(--border); border-radius: var(--radius-sm); }
  .segments button, .refresh { border: 0; padding: 5px 8px; background: transparent; color: var(--text); font: inherit; font-size: var(--fs-md); cursor: pointer; }
  .segments button + button { border-left: 1px solid var(--border); }
  .segments button.active { background: var(--surface); font-weight: 700; }
  .segments button:disabled { cursor: not-allowed; opacity: .55; }
  .refresh { border: 1px solid var(--border); border-radius: var(--radius-sm); }
  .error { color: var(--danger, #a32d2d); font-size: var(--fs-md); }
  @media (max-width: 600px) { .policy-row { flex-direction: column; } }
</style>
