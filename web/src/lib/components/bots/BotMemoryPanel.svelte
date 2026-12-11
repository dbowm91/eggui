<script lang="ts">
  import type { BotRecord } from '../../api';
  import { app } from '../../app-state.svelte';
  import {
    botDreamHour,
    botDreamHourMax,
    botDreamHourMin,
    canDream,
    dreamBlockedExplanation,
    messageIdPrefix
  } from '../../bots-state.svelte';
  import { formatAbsoluteTimestamp, formatBytes } from '../../format';
  import type { BotMemoryEpisode, BotMemoryPolicy } from '../../api';
  import { botMemoryEpisodes, botMemoryPolicy, patchBotMemoryPolicy } from '../../api';

  import Button from '../ui/Button.svelte';
  import BotMemoryProposals from './BotMemoryProposals.svelte';
  import BotMemoryHarness from './BotMemoryHarness.svelte';
  import BotDemonstrationCapture from './BotDemonstrationCapture.svelte';

  type BotMemoryPolicyDraft = Pick<
    BotMemoryPolicy,
    | 'quota_items'
    | 'quota_episodes'
    | 'quota_nodes'
    | 'quota_bytes'
    | 'warm_episode_days'
    | 'cold_episode_days'
  >;

  // Bots M004: the Settings memory panel. Continuity, the dream schedule and the
  // rolling-summary diagnostics are internal context for the bot's runs; none of
  // it is chat content and none of it is rendered in the transcript.
  let { bot }: { bot: BotRecord } = $props();

  // The fetch is lazy: a collapsed panel costs nothing, and Settings can hold
  // several bots. The workspace signal refreshes whatever already loaded.
  let open = $state(false);
  // svelte-ignore state_referenced_locally
  let dreamHourDraft = $state<number | undefined>(botDreamHour(bot));
  // svelte-ignore state_referenced_locally
  let ownerContextEnabled = $state(bot.owner_context_enabled ?? true);
  let retention = $state<'all' | 'hot' | 'warm' | 'cold' | 'archive'>('all');
  let episodes = $state<BotMemoryEpisode[]>([]);
  let episodeCounts = $state<Record<string, number>>({});
  let nodeCounts = $state<Record<string, number>>({});
  let memoryPolicy = $state<BotMemoryPolicy | null>(null);
  let memoryPolicyDraft = $state<BotMemoryPolicyDraft | null>(null);
  let policySaving = $state(false);
  let policySaveError = $state('');
  let retentionLoading = $state(false);
  let retentionError = $state('');

  const bodyId = $derived(`bot-memory-body-${bot.id}`);
  const ownerContextDescriptionId = $derived(`bot-memory-owner-context-help-${bot.id}`);
  const noteHeadingId = $derived(`bot-memory-note-title-${bot.id}`);
  const blockedExplanation = $derived(dreamBlockedExplanation(bot));
  const busy = $derived(app.botActionBusy === bot.id);
  const continuity = $derived(app.botContinuity(bot.id));
  const loading = $derived(app.botContinuityLoading(bot.id));
  const loadError = $derived(app.botContinuityError(bot.id));
  const saveError = $derived(app.botDreamHourError(bot.id));
  const policyDraftError = $derived.by(() =>
    memoryPolicyDraft ? validateMemoryPolicyDraft(memoryPolicyDraft) : ''
  );

  const continuityVersion = $derived(continuity?.continuity_version ?? bot.continuity_version ?? 0);
  const lastDreamedAt = $derived(
    continuity ? continuity.last_dream_at_ms : (bot.last_dream_at_ms ?? null)
  );
  const note = $derived(continuity?.continuity ?? null);
  // Bots M012: the note the current one replaced, and how many rewrites the
  // shrink guard refused. Both are optional on a pre-M012 server.
  const previousNote = $derived(continuity?.previous_continuity ?? null);
  const previousNoteAt = $derived(continuity?.previous_continuity_at_ms ?? null);
  const refusals = $derived(
    typeof continuity?.continuity_refusals === 'number' &&
      Number.isFinite(continuity.continuity_refusals)
      ? Math.max(0, Math.trunc(continuity.continuity_refusals))
      : 0
  );
  const previousNoteLabel = $derived(
    previousNoteAt === null || previousNoteAt === undefined
      ? 'Previous note'
      : `Previous note · ${formatAbsoluteTimestamp(previousNoteAt)}`
  );
  const refusalLabel = $derived(
    `${refusals.toLocaleString()} ${refusals === 1 ? 'rewrite' : 'rewrites'} refused by the shrink guard. The current note is unchanged.`
  );
  const summaryVersion = $derived(continuity?.summary_version ?? bot.summary_version ?? 0);
  const summaryUpdatedAt = $derived(
    continuity ? continuity.summary_updated_at_ms : (bot.summary_updated_at_ms ?? null)
  );
  const summaryThrough = $derived(
    continuity ? continuity.summary_through_message_id : (bot.summary_through_message_id ?? null)
  );

  const lastDreamedLabel = $derived(
    lastDreamedAt === null || lastDreamedAt === undefined
      ? 'Never dreamed'
      : `Last dreamed ${formatAbsoluteTimestamp(lastDreamedAt)}`
  );

  const summaryLabel = $derived.by(() => {
    if (!summaryVersion) return 'No summary yet';
    const parts = [`Summary v${summaryVersion}`];
    if (summaryUpdatedAt !== null && summaryUpdatedAt !== undefined) {
      parts.push(`updated ${formatAbsoluteTimestamp(summaryUpdatedAt)}`);
    }
    if (summaryThrough) parts.push(`through message ${messageIdPrefix(summaryThrough)}`);
    return parts.join(' · ');
  });

  function toggle() {
    open = !open;
    if (!open) return;
    // Opening is the only moment a panel starts a fetch; the signal keeps it fresh.
    void app.loadBotContinuity(bot.id);
    // Bots M013: the review queue loads beside the note.
    void app.loadMemoryProposals(bot.id, app.memoryProposalStatus(bot.id));
    // Memory M016: episodes and retention load with the panel.
    void loadRetention();
  }

  async function dreamNow() {
    if (!canDream(bot)) return;
    await app.dreamBot(bot.id);
  }

  async function saveDreamHour(event: SubmitEvent) {
    event.preventDefault();
    if (dreamHourDraft === undefined) return;
    const saved = await app.setBotDreamHour(bot.id, dreamHourDraft);
    // A refusal never writes optimistically: the field returns to the stored hour.
    if (!saved) dreamHourDraft = botDreamHour(bot);
  }

  function memoryPolicyDraftFrom(policy: BotMemoryPolicy): BotMemoryPolicyDraft {
    return {
      quota_items: policy.quota_items,
      quota_episodes: policy.quota_episodes,
      quota_nodes: policy.quota_nodes,
      quota_bytes: policy.quota_bytes,
      warm_episode_days: policy.warm_episode_days,
      cold_episode_days: policy.cold_episode_days
    };
  }

  function validateMemoryPolicyDraft(draft: BotMemoryPolicyDraft): string {
    const limits: Array<{ key: keyof BotMemoryPolicyDraft; label: string; max: number }> = [
      { key: 'quota_items', label: 'Item quota', max: 1_000_000 },
      { key: 'quota_episodes', label: 'Episode quota', max: 10_000_000 },
      { key: 'quota_nodes', label: 'Node quota', max: 1_000_000 },
      { key: 'quota_bytes', label: 'Byte quota', max: 1_073_741_824 },
      { key: 'warm_episode_days', label: 'Warm retention', max: 3_650 },
      { key: 'cold_episode_days', label: 'Cold retention', max: 3_650 }
    ];
    for (const field of limits) {
      const value = draft[field.key];
      if (!Number.isInteger(value) || value < 1 || value > field.max) {
        return field.label + ' must be an integer from 1 to ' + field.max.toLocaleString() + '.';
      }
    }
    if (draft.cold_episode_days < draft.warm_episode_days) {
      return 'Cold retention must be at least warm retention.';
    }
    return '';
  }

  async function saveMemoryPolicy(event: SubmitEvent) {
    event.preventDefault();
    if (!memoryPolicy || !memoryPolicyDraft || policyDraftError) return;
    const storedPolicy = memoryPolicy;
    const draft = { ...memoryPolicyDraft };
    policySaving = true;
    policySaveError = '';
    try {
      const saved = await patchBotMemoryPolicy(bot.id, draft);
      memoryPolicy = saved;
      memoryPolicyDraft = memoryPolicyDraftFrom(saved);
    } catch (cause) {
      memoryPolicyDraft = memoryPolicyDraftFrom(storedPolicy);
      policySaveError = cause instanceof Error ? cause.message : 'Memory policy could not be saved.';
    } finally {
      policySaving = false;
    }
  }

  async function loadRetention() {
    retentionLoading = true;
    retentionError = '';
    try {
      const [list, policy] = await Promise.all([
        botMemoryEpisodes(bot.id, retention),
        botMemoryPolicy(bot.id)
      ]);
      episodes = list.episodes;
      episodeCounts = list.counts;
      nodeCounts = list.node_counts;
      memoryPolicy = policy;
      memoryPolicyDraft = memoryPolicyDraftFrom(policy);
    } catch (cause) {
      retentionError = cause instanceof Error ? cause.message : 'Retention could not be loaded.';
    } finally {
      retentionLoading = false;
    }
  }

  async function setRetention(event: Event) {
    retention = (event.currentTarget as HTMLSelectElement).value as typeof retention;
    await loadRetention();
  }

  async function saveOwnerContext(event: Event) {
    const enabled = (event.currentTarget as HTMLInputElement).checked;
    ownerContextEnabled = enabled;
    const saved = await app.setBotOwnerContextEnabled(bot.id, enabled);
    // Keep the stored value visible after a refused update.
    if (!saved) ownerContextEnabled = bot.owner_context_enabled ?? true;
  }
</script>

<section class="bot-memory" aria-label="Memory for {bot.name}" data-bot-memory={bot.id}>
  <div class="bot-memory-head">
    <h4 class="bot-memory-title">Memory</h4>
    <button
      type="button"
      class="btn btn--ghost btn--sm bot-memory-toggle"
      aria-label="{open ? 'Hide' : 'Show'} memory for {bot.name}"
      aria-expanded={open}
      aria-controls={open ? bodyId : undefined}
      onclick={toggle}
    >
      {open ? 'Hide memory' : 'Show memory'}
    </button>
  </div>

  {#if open}
    <div class="bot-memory-body" id={bodyId}>
      <div class="bot-memory-note" role="region" aria-labelledby={noteHeadingId}>
        <div class="bot-memory-note-head">
          <h5 id={noteHeadingId}>Continuity note</h5>
          <span class="bot-memory-note-meta">
            v{continuityVersion} · {lastDreamedLabel}
          </span>
        </div>
        {#if loadError}
          <p class="error-text" role="alert">{loadError}</p>
        {/if}
        {#if loading && !continuity}
          <p class="hint">Loading continuity…</p>
        {:else if note}
          <p class="bot-memory-note-text">{note}</p>
        {:else if !loadError}
          <p class="hint">No continuity note yet. A dream writes one.</p>
        {/if}
        {#if refusals > 0}
          <p class="bot-memory-refusals" role="status">{refusalLabel}</p>
        {/if}
        {#if previousNote}
          <details class="bot-memory-previous">
            <summary>{previousNoteLabel}</summary>
            <p class="bot-memory-note-text">{previousNote}</p>
            <p class="hint">
              Kept so one bad rewrite can never erase this bot's goals. There is no restore action
              yet; copying it back is a normal edit.
            </p>
          </details>
        {/if}
      </div>

      <div class="bot-memory-dream">
        <Button
          variant="secondary"
          size="sm"
          label="Dream now for {bot.name}"
          title={blockedExplanation || undefined}
          disabled={busy || !canDream(bot)}
          onclick={() => void dreamNow()}
        >
          Dream now
        </Button>
        {#if blockedExplanation}
          <p class="hint bot-memory-blocked">{blockedExplanation}</p>
        {/if}
      </div>

      <div class="bot-memory-owner-context">
        <label class="check-row">
          <input
            type="checkbox"
            aria-label="Owner context for {bot.name}"
            aria-describedby={ownerContextDescriptionId}
            checked={ownerContextEnabled}
            disabled={busy}
            onchange={(event) => void saveOwnerContext(event)}
          />
          <span>Owner context</span>
        </label>
        <p class="hint" id={ownerContextDescriptionId}>
          The bot can read your global memory as reference. It cannot change it.
        </p>
      </div>

      <div class="bot-memory-retention">
        <h5>Retention</h5>
        {#if retentionLoading}
          <p class="hint">Loading episodes…</p>
        {:else if retentionError}
          <p class="error-text" role="alert">{retentionError}</p>
        {:else}
          {#if memoryPolicy}
            <p class="hint">
              Quotas: {memoryPolicy.quota_items} items · {memoryPolicy.quota_episodes} episodes ·
              {memoryPolicy.quota_nodes} nodes · {formatBytes(memoryPolicy.quota_bytes)}.
              Warm {memoryPolicy.warm_episode_days}d · cold {memoryPolicy.cold_episode_days}d.
            </p>
          {/if}
          {#if memoryPolicy}
            <div class="bot-memory-last-run">
              <h5>Last maintenance</h5>
              {#if memoryPolicy.last_maintenance}
                <p class="hint">
                  Ran {formatAbsoluteTimestamp(memoryPolicy.last_maintenance.ran_at_ms)} ·
                  {memoryPolicy.last_maintenance.rollups.toLocaleString()} rollups ·
                  {memoryPolicy.last_maintenance.demoted_episodes.toLocaleString()} episodes and
                  {memoryPolicy.last_maintenance.demoted_nodes.toLocaleString()} nodes demoted ·
                  Quota {memoryPolicy.last_maintenance.quota_exceeded ? 'exceeded' : 'not exceeded'} ·
                  {formatBytes(memoryPolicy.last_maintenance.bytes)} eligible.
                </p>
              {:else}
                <p class="hint">No maintenance pass yet.</p>
              {/if}
            </div>
            <form
              class="bot-memory-policy-form"
              onsubmit={(event) => void saveMemoryPolicy(event)}
              novalidate
            >
              <h5>Quota and retention settings</h5>
              {#if memoryPolicyDraft}
                <div class="bot-memory-policy-fields">
                  <label class="field">
                    <span>Items</span>
                    <input class="input" type="number" min="1" max="1000000" step="1"
                      aria-label="Item quota for {bot.name}" bind:value={memoryPolicyDraft.quota_items}
                      disabled={policySaving} oninput={() => (policySaveError = '')} />
                  </label>
                  <label class="field">
                    <span>Episodes</span>
                    <input class="input" type="number" min="1" max="10000000" step="1"
                      aria-label="Episode quota for {bot.name}" bind:value={memoryPolicyDraft.quota_episodes}
                      disabled={policySaving} oninput={() => (policySaveError = '')} />
                  </label>
                  <label class="field">
                    <span>Nodes</span>
                    <input class="input" type="number" min="1" max="1000000" step="1"
                      aria-label="Node quota for {bot.name}" bind:value={memoryPolicyDraft.quota_nodes}
                      disabled={policySaving} oninput={() => (policySaveError = '')} />
                  </label>
                  <label class="field">
                    <span>Eligible bytes</span>
                    <input class="input" type="number" min="1" max="1073741824" step="1"
                      aria-label="Byte quota for {bot.name}" bind:value={memoryPolicyDraft.quota_bytes}
                      disabled={policySaving} oninput={() => (policySaveError = '')} />
                  </label>
                  <label class="field">
                    <span>Warm days</span>
                    <input class="input" type="number" min="1" max="3650" step="1"
                      aria-label="Warm retention days for {bot.name}" bind:value={memoryPolicyDraft.warm_episode_days}
                      disabled={policySaving} oninput={() => (policySaveError = '')} />
                  </label>
                  <label class="field">
                    <span>Cold days</span>
                    <input class="input" type="number" min="1" max="3650" step="1"
                      aria-label="Cold retention days for {bot.name}" bind:value={memoryPolicyDraft.cold_episode_days}
                      disabled={policySaving} oninput={() => (policySaveError = '')} />
                  </label>
                </div>
                {#if policyDraftError}
                  <p class="error-text" role="alert">{policyDraftError}</p>
                {/if}
                {#if policySaveError}
                  <p class="error-text" role="alert">{policySaveError}</p>
                {/if}
                <Button
                  variant="secondary"
                  size="sm"
                  type="submit"
                  label="Save memory quota settings for {bot.name}"
                  disabled={policySaving || Boolean(policyDraftError)}
                >
                  {policySaving ? 'Saving…' : 'Save quota settings'}
                </Button>
              {/if}
            </form>
          {/if}
          <p class="hint">
            Episodes: {episodeCounts.hot ?? 0} hot · {episodeCounts.warm ?? 0} warm ·
            {episodeCounts.cold ?? 0} cold · {episodeCounts.archive ?? 0} archive.
            Nodes: {nodeCounts.hot ?? 0} hot · {nodeCounts.warm ?? 0} warm ·
            {nodeCounts.cold ?? 0} cold · {nodeCounts.archive ?? 0} archive.
          </p>
          <label class="field">
            <span>Episode class</span>
            <select class="input" value={retention} onchange={(event) => void setRetention(event)}>
              <option value="all">All</option>
              <option value="hot">Hot</option>
              <option value="warm">Warm</option>
              <option value="cold">Cold</option>
              <option value="archive">Archive</option>
            </select>
          </label>
          {#if episodes.length}
            <ul class="bot-memory-episodes">
              {#each episodes as episode (episode.id)}
                <li>
                  <span class="badge">{episode.retention_class}</span>
                  <strong>{episode.title}</strong>
                  <span class="hint">{episode.source}</span>
                </li>
              {/each}
            </ul>
          {:else}
            <p class="hint">No episodes in this class.</p>
          {/if}
        {/if}
      </div>

      <form class="bot-memory-form" onsubmit={(event) => void saveDreamHour(event)} novalidate>
        <label class="field">
          <span>Dream hour (local time)</span>
          <input
            class="input"
            type="number"
            min={botDreamHourMin}
            max={botDreamHourMax}
            step="1"
            inputmode="numeric"
            aria-label="Dream hour (local time) for {bot.name}"
            bind:value={dreamHourDraft}
            disabled={busy}
          />
        </label>
        <Button
          variant="secondary"
          size="sm"
          type="submit"
          label="Save dream hour for {bot.name}"
          disabled={busy || dreamHourDraft === undefined}
        >
          {busy ? 'Saving…' : 'Save'}
        </Button>
        <p class="hint bot-memory-form-hint">
          A dream consolidates memory and refreshes the continuity note at this local hour (0–23).
        </p>
      </form>
      {#if saveError}
        <p class="error-text" role="alert">{saveError}</p>
      {/if}

      <p class="bot-memory-summary">
        {summaryLabel}
        <span class="bot-memory-summary-note">
          This summary is internal context for the bot's runs, not a message in this conversation.
        </span>
      </p>

      <div class="bot-memory-context">
        <Button
          variant="secondary"
          size="sm"
          label="Open context for {bot.name}"
          onclick={() => app.openBotContext(bot.conversation_id)}
        >
          Open context
        </Button>
        <p class="hint">
          Shows the bounded summary, recent tail, continuity note and memory the bot's next turn
          receives.
        </p>
      </div>

      <BotMemoryHarness {bot} />
      <BotMemoryProposals {bot} />

      <!-- Bots M030: turn the bot's last completed run into a playbook draft. -->
      <BotDemonstrationCapture {bot} />
    </div>
  {/if}
</section>

<style>
  .bot-memory {
    display: grid;
    gap: 6px;
    min-width: 0;
    border-top: 1px solid var(--border);
    padding-top: 8px;
  }

  .bot-memory-head {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .bot-memory-title {
    margin: 0;
    font-size: var(--fs-md);
    font-weight: 650;
  }

  .bot-memory-toggle {
    margin-left: auto;
  }

  .bot-memory-body {
    display: grid;
    gap: 8px;
    min-width: 0;
  }

  .bot-memory-note {
    display: grid;
    gap: 4px;
    min-width: 0;
  }

  .bot-memory-note-head {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 2px 10px;
    min-width: 0;
  }

  .bot-memory-note-head h5 {
    margin: 0;
    color: var(--muted);
    font-size: var(--fs-sm);
    font-weight: 650;
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }

  /* Version and last-dreamed time are plain text, never colour-only. */
  .bot-memory-note-meta {
    color: var(--muted);
    font-size: var(--fs-md);
  }

  /* The note is read-only; a bounded block keeps a long note from pushing the
     rest of Settings away while preserving its line breaks. */
  .bot-memory-refusals {
    margin: 6px 0 0;
    color: var(--muted);
    font-size: var(--fs-md);
  }

  .bot-memory-previous {
    margin-top: 8px;
    border-top: 1px dashed var(--border);
    padding-top: 8px;
  }

  .bot-memory-previous summary {
    cursor: pointer;
    color: var(--muted);
    font-size: var(--fs-md);
  }

  .bot-memory-note-text {
    max-height: 170px;
    margin: 0;
    overflow-y: auto;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    padding: 6px 8px;
    background: color-mix(in srgb, var(--surface-raised) 60%, transparent);
    font-size: var(--fs-md);
    line-height: 1.45;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }

  .bot-memory-dream {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 10px;
    min-width: 0;
  }

  .bot-memory-retention { display: grid; gap: 6px; border-top: 1px solid var(--border); padding-top: 8px; }
  .bot-memory-retention h5 { margin: 0; font-size: var(--fs-md); }
  .bot-memory-episodes { display: grid; gap: 4px; margin: 0; padding: 0; list-style: none; }
  .bot-memory-episodes li { display: flex; flex-wrap: wrap; gap: 6px; align-items: baseline; font-size: var(--fs-md); }
  .bot-memory-last-run { display: grid; gap: 4px; }
  .bot-memory-last-run h5, .bot-memory-policy-form h5 { margin: 0; font-size: var(--fs-md); }
  .bot-memory-policy-form { display: grid; gap: 6px; }
  .bot-memory-policy-fields {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
    gap: 6px 10px;
  }
  .bot-memory-policy-fields .field { min-width: 0; }
  .bot-memory-owner-context .hint {
    margin: 3px 0 0;
  }

  .bot-memory-blocked {
    margin: 0;
  }

  .bot-memory-form {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: 6px 10px;
    min-width: 0;
  }

  .bot-memory-form .field {
    max-width: 160px;
  }

  .bot-memory-form-hint {
    flex-basis: 100%;
    margin: 0;
  }

  .bot-memory-summary {
    margin: 0;
    color: var(--muted);
    font-size: var(--fs-sm);
  }

  .bot-memory-summary-note {
    display: block;
  }

  .bot-memory-context {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 10px;
    min-width: 0;
    border-top: 1px solid var(--border);
    padding-top: 8px;
  }

  .bot-memory-context .hint {
    flex: 1 1 220px;
    margin: 0;
  }
</style>
