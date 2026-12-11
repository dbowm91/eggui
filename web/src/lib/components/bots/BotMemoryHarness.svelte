<script lang="ts">
  import { onMount } from 'svelte';
  import type { BotMemoryHarnessState, BotRecord, MemoryHarnessConfig, MemoryHarnessEdit, MemoryHarnessProfile, MemoryHarnessRun } from '../../api';
  import { assignBotMemoryProfile, botMemoryHarness, botMemoryHarnessLog, createMemoryHarnessProfile, createMemoryHarnessRun, memoryHarnessProfiles, patchBotMemoryHarness, retireMemoryHarnessProfile, rollbackBotMemoryProfile } from '../../api';

  let { bot }: { bot: BotRecord } = $props();
  const defaults: MemoryHarnessConfig = {
    relevance_weight: 3, importance_weight: 2, recency_weight: 0.5, confidence_weight: 1,
    use_weight: 0.5, pinned_weight: 2, profile_weight: 1, owner_evidence_weight: 0.75,
    project_scope_weight: 5, candidate_limit: 32, block_bytes: 12288, owner_context_bytes: 2048,
    owner_context_items: 6, unused_retention_days: 180, consolidation_jaccard: 0.85,
    episode_rollup_threshold: 24, warm_episode_days: 90, extraction_debounce_seconds: 90,
    query_expansion_enabled: true, second_pass_enabled: false
  };
  type WeightKey = 'relevance_weight' | 'importance_weight' | 'recency_weight' | 'confidence_weight' | 'use_weight' | 'pinned_weight' | 'profile_weight' | 'owner_evidence_weight' | 'project_scope_weight';
  const weightFields: { key: WeightKey; label: string; max: number }[] = [
    { key: 'relevance_weight', label: 'Relevance weight', max: 5 }, { key: 'importance_weight', label: 'Importance weight', max: 5 },
    { key: 'recency_weight', label: 'Recency weight', max: 2 }, { key: 'confidence_weight', label: 'Confidence weight', max: 2 },
    { key: 'use_weight', label: 'Use weight', max: 2 }, { key: 'pinned_weight', label: 'Pinned weight', max: 5 },
    { key: 'profile_weight', label: 'Profile weight', max: 5 }, { key: 'owner_evidence_weight', label: 'Owner evidence weight', max: 2 },
    { key: 'project_scope_weight', label: 'Project scope weight', max: 10 }
  ];

  let profiles = $state<MemoryHarnessProfile[]>([]);
  let harness = $state<BotMemoryHarnessState | null>(null);
  let lastRun = $state<MemoryHarnessRun | null>(null);
  let decisions = $state<MemoryHarnessEdit[]>([]);
  let logError = $state('');
  let selectedProfileId = $state('default');
  let profileName = $state('Memory profile');
  let draft = $state<MemoryHarnessConfig>({ ...defaults });
  let loading = $state(true);
  let busy = $state(false);
  let error = $state('');
  let notice = $state('');
  const modelKey = $derived(bot.model_connection_id && bot.model_id ? bot.model_connection_id + ':' + bot.model_id : '');
  const selectedProfile = $derived(profiles.find(profile => profile.id === selectedProfileId) ?? null);
  const canAssign = $derived(Boolean(selectedProfile && selectedProfile.id !== 'default' && lastRun?.status === 'completed' && lastRun.profile_id === selectedProfile.id && lastRun.model_key === modelKey));
  const changedKeys = $derived(Object.keys(draft).filter(key => draft[key as keyof MemoryHarnessConfig] !== defaults[key as keyof MemoryHarnessConfig]));
  const metrics = $derived.by(() => {
    if (!lastRun?.metrics_json) return null;
    try { return JSON.parse(lastRun.metrics_json) as { evaluation_set?: string; mean_reciprocal_rank?: number; hit_at_1?: number; hit_at_3?: number }; }
    catch { return null; }
  });
  type CanaryWindowSummary = {
    snapshot_count?: number;
    snapshot_present_rate?: number | null;
    memory_omitted_rate?: number | null;
    zero_item_rate?: number | null;
    owner_context_failure_rate?: number | null;
    truncated_rate?: number | null;
    mean_rendered_bytes?: number | null;
  };
  type CanaryEvidence = {
    canary?: boolean;
    decision?: string;
    decision_reason?: string;
    unmeasured_reason?: string | null;
    sample_size?: number;
    baseline_window?: CanaryWindowSummary;
    observed_window?: CanaryWindowSummary;
  };
  function canaryEvidence(decision: MemoryHarnessEdit): CanaryEvidence | null {
    try {
      const evidence = JSON.parse(decision.evidence_json) as CanaryEvidence;
      return evidence.canary === true ? evidence : null;
    } catch { return null; }
  }
  function formatRate(value?: number | null): string {
    return value == null ? '—' : (value * 100).toFixed(0) + '%';
  }

  async function refresh() {
    loading = true; error = '';
    try {
      const [profileRows, state] = await Promise.all([memoryHarnessProfiles(), botMemoryHarness(bot.id)]);
      profiles = profileRows; harness = state; lastRun = state.last_evaluation;
      try { decisions = (await botMemoryHarnessLog(bot.id)).decisions; logError = ''; }
      catch { decisions = []; logError = 'Decision log is unavailable.'; }
      selectedProfileId = state.profile_id || 'default';
      const row = profileRows.find(profile => profile.id === 'default');
      if (row) {
        try { draft = { ...defaults, ...(JSON.parse(row.config_json) as Partial<MemoryHarnessConfig>) }; }
        catch { draft = { ...defaults }; }
      }
    } catch (cause) { error = cause instanceof Error ? cause.message : 'Memory harness could not be loaded.'; }
    finally { loading = false; }
  }

  async function act(action: () => Promise<unknown>, success: string) {
    busy = true; error = ''; notice = '';
    try { await action(); notice = success; await refresh(); }
    catch (cause) { error = cause instanceof Error ? cause.message : 'The memory harness update failed.'; }
    finally { busy = false; }
  }
  async function setEnabled(event: Event) {
    const enabled = (event.currentTarget as HTMLInputElement).checked;
    await act(() => patchBotMemoryHarness(bot.id, { enabled }), enabled ? 'Harness enabled.' : 'Harness disabled; default memory is in use.');
  }
  async function setPaused(event: Event) {
    const paused = (event.currentTarget as HTMLInputElement).checked;
    await act(() => patchBotMemoryHarness(bot.id, { paused }), paused ? 'Paused; the current harness remains active.' : 'Harness development resumed.');
  }
  async function createProfile(event: SubmitEvent) {
    event.preventDefault();
    if (!modelKey) { error = 'Choose a bot connection and model before creating a profile.'; return; }
    busy = true; error = ''; notice = '';
    try {
      const profile = await createMemoryHarnessProfile({ name: profileName.trim(), model_key: modelKey, parent_profile_id: 'default', config: draft });
      selectedProfileId = profile.id; notice = 'Draft profile created. Evaluate it before assigning it.';
      await refresh(); selectedProfileId = profile.id;
    } catch (cause) { error = cause instanceof Error ? cause.message : 'The profile could not be created.'; }
    finally { busy = false; }
  }
  async function evaluateSelected() {
    if (!selectedProfile) return;
    await act(() => createMemoryHarnessRun({ profile_id: selectedProfile.id, bot_id: bot.id, kind: 'shadow' }).then(run => { lastRun = run; }), 'Held-out evaluation completed.');
  }
  async function assignSelected() {
    if (selectedProfile) await act(() => assignBotMemoryProfile(bot.id, selectedProfile.id), 'Profile assigned for this model.');
  }
  async function rollback() { await act(() => rollbackBotMemoryProfile(bot.id), 'Rolled back to the compatible previous profile or default.'); }
  async function retireSelected() {
    if (selectedProfile && selectedProfile.id !== 'default') await act(() => retireMemoryHarnessProfile(selectedProfile.id), 'Profile retired; any active bot falls back to default.');
  }
  onMount(() => { void refresh(); });
</script>

<section class="harness" aria-label="Memory harness for {bot.name}" data-memory-harness={bot.id}>
  <h5>Harness</h5>
  {#if loading}
    <p class="hint">Loading harness…</p>
  {:else if harness}
    <div class="switches">
      <label><input type="checkbox" checked={harness.enabled} disabled={busy} onchange={setEnabled} /> Development enabled</label>
      <label><input type="checkbox" checked={harness.paused} disabled={busy} onchange={setPaused} /> Paused</label>
    </div>
    <p class="hint">
      {#if harness.fallback_reason}
        Default in use — {harness.fallback_reason.split('_').join(' ')}.
      {:else if harness.source === 'bot'}
        Overlay in use for this model.
      {:else}
        Default profile in use.
      {/if}
      {#if harness.paused} Paused — the current harness stays active.{/if}
    </p>
    <dl>
      <div><dt>Profile</dt><dd>{harness.profile_id} · v{harness.profile_version}</dd></div>
      <div><dt>Model key</dt><dd>{harness.model_key || 'No model selected'}</dd></div>
      <div><dt>Source</dt><dd>{harness.source}</dd></div>
      <div><dt>Last evaluation</dt><dd>{lastRun ? lastRun.status + ' · ' + lastRun.kind : 'Not evaluated'}</dd></div>
    </dl>
    <div class="decisions">
      <h6>Recent decisions</h6>
      <p class="hint">Validated candidates apply automatically after held-out checks and a canary. There is no per-change approval step; use the controls above to pause, disable, or roll back.</p>
      {#if logError}
        <p class="hint" role="status">{logError}</p>
      {:else if decisions.length}
        <ul>
          {#each decisions as decision (decision.id)}
            {@const canary = canaryEvidence(decision)}
            <li>
              <span class="badge">{decision.decision}{decision.canary_result ? ' · ' + decision.canary_result : ''}</span>
              <strong>{decision.problem_key}</strong>
              <span class="hint">{new Date(decision.created_at_ms).toLocaleString()} · {decision.rationale}</span>
              <span class="hint">predicted {decision.predicted_outcome} · observed {decision.observed_outcome ?? 'pending'} · model {decision.model_key}</span>
              {#if canary}
                <span class="hint">Canary {canary.decision ?? decision.canary_result ?? 'pending'} · sample {canary.observed_window?.snapshot_count ?? canary.sample_size ?? 0} snapshots</span>
                <span class="hint">present {formatRate(canary.observed_window?.snapshot_present_rate)} vs baseline {formatRate(canary.baseline_window?.snapshot_present_rate)} · omitted {formatRate(canary.observed_window?.memory_omitted_rate)} vs baseline {formatRate(canary.baseline_window?.memory_omitted_rate)}</span>
                <span class="hint">zero items {formatRate(canary.observed_window?.zero_item_rate)} vs baseline {formatRate(canary.baseline_window?.zero_item_rate)} · owner failures {formatRate(canary.observed_window?.owner_context_failure_rate)} vs baseline {formatRate(canary.baseline_window?.owner_context_failure_rate)} · truncated {formatRate(canary.observed_window?.truncated_rate)} vs baseline {formatRate(canary.baseline_window?.truncated_rate)} · mean bytes {canary.observed_window?.mean_rendered_bytes ?? '—'} vs baseline {canary.baseline_window?.mean_rendered_bytes ?? '—'}</span>
                {#if canary.unmeasured_reason}
                  <span class="hint">Unmeasured: {canary.unmeasured_reason}</span>
                {:else if canary.decision_reason}
                  <span class="hint">Canary reason: {canary.decision_reason}</span>
                {/if}
              {/if}
            </li>
          {/each}
        </ul>
      {:else}
        <p class="hint">No harness decisions yet.</p>
      {/if}
    </div>
    {#if lastRun}
      <p class="hint" data-run-id={lastRun.id}>
        {metrics?.evaluation_set ?? 'Held-out report'} · MRR {metrics?.mean_reciprocal_rank?.toFixed(3) ?? '—'} · Hit@1 {metrics?.hit_at_1?.toFixed(2) ?? '—'}
        <a href={'/api/v1/memory/harness/runs/' + encodeURIComponent(lastRun.id)} target="_blank" rel="noreferrer">Evaluation report</a>
      </p>
    {/if}
    <div class="profile-actions">
      <label><span>Profile</span>
        <select bind:value={selectedProfileId} disabled={busy}>
          {#each profiles as profile (profile.id)}
            <option value={profile.id} disabled={profile.status === 'retired'}>{profile.name} v{profile.version} · {profile.status}</option>
          {/each}
        </select>
      </label>
      <button type="button" disabled={busy || !selectedProfile} onclick={() => void evaluateSelected()}>Evaluate</button>
      <button type="button" disabled={busy || !canAssign} onclick={() => void assignSelected()}>Assign</button>
      <button type="button" disabled={busy || !harness.previous_profile_id} onclick={() => void rollback()}>Rollback</button>
      <button type="button" disabled={busy || !selectedProfile || selectedProfile.id === 'default'} onclick={() => void retireSelected()}>Retire</button>
    </div>
    <details class="editor">
      <summary>Create a bounded profile</summary>
      <form onsubmit={(event) => void createProfile(event)}>
        <label class="field"><span>Profile name</span><input class="input" bind:value={profileName} maxlength="80" required /></label>
        <div class="weight-grid">
          {#each weightFields as field (field.key)}
            <label class="field"><span>{field.label}</span><input class="input" type="number" min="0" max={field.max} step="0.05" bind:value={draft[field.key]} /></label>
          {/each}
        </div>
        <div class="budget-grid">
          <label class="field"><span>Candidate limit (8–64)</span><input class="input" type="number" min="8" max="64" step="1" bind:value={draft.candidate_limit} /></label>
          <label class="field"><span>Block bytes (4096–16384)</span><input class="input" type="number" min="4096" max="16384" step="1" bind:value={draft.block_bytes} /></label>
          <label class="field"><span>Owner context bytes (0–4096)</span><input class="input" type="number" min="0" max="4096" step="1" bind:value={draft.owner_context_bytes} /></label>
          <label class="field"><span>Owner context items (0–12)</span><input class="input" type="number" min="0" max="12" step="1" bind:value={draft.owner_context_items} /></label>
          <label class="field"><span>Unused retention days (30–730)</span><input class="input" type="number" min="30" max="730" step="1" bind:value={draft.unused_retention_days} /></label>
        </div>
        <label><input type="checkbox" bind:checked={draft.query_expansion_enabled} /> Query expansion</label>
        <p class="hint">Changed from default: {changedKeys.length ? changedKeys.join(', ') : 'none'}.</p>
        <p class="hint">Maintenance and second-pass settings stay fixed in M018. Profiles are model-keyed and do not change memory rows.</p>
        <button type="submit" disabled={busy || !modelKey}>{busy ? 'Saving…' : 'Create draft'}</button>
      </form>
    </details>
    {#if error}<p class="error-text" role="alert">{error}</p>{/if}
    {#if notice}<p class="hint" role="status">{notice}</p>{/if}
  {:else}
    <p class="error-text" role="alert">{error || 'Harness state is unavailable.'}</p>
  {/if}
</section>

<style>
  .harness { display: grid; gap: 8px; border-top: 1px solid var(--border); padding-top: 8px; }
  .harness h5 { margin: 0; font-size: var(--fs-md); }
  .switches, .profile-actions { display: flex; flex-wrap: wrap; align-items: end; gap: 8px; }
  .profile-actions label { display: grid; gap: 3px; min-width: 180px; }
  .harness dl { display: grid; gap: 3px; margin: 0; font-size: var(--fs-md); }
  .harness dl div { display: flex; gap: 8px; }
  .harness dt { color: var(--muted); min-width: 90px; }
  .harness dd { margin: 0; overflow-wrap: anywhere; }
  .decisions h6 { margin: 0 0 4px; font-size: var(--fs-md); }
  .decisions ul { display: grid; gap: 6px; margin: 0; padding: 0; list-style: none; }
  .decisions li { display: grid; gap: 2px; font-size: var(--fs-md); }
  .editor form { display: grid; gap: 8px; padding-top: 8px; }
  .weight-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(140px, 1fr)); gap: 6px; }
  .budget-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(160px, 1fr)); gap: 6px; }
  .field { display: grid; gap: 3px; font-size: var(--fs-md); }
  .hint { margin: 0; color: var(--muted); font-size: var(--fs-md); }
</style>
