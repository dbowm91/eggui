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
  import { formatAbsoluteTimestamp } from '../../format';
  import Button from '../ui/Button.svelte';
  import BotMemoryProposals from './BotMemoryProposals.svelte';

  // Bots M004: the Settings memory panel. Continuity, the dream schedule and the
  // rolling-summary diagnostics are internal context for the bot's runs; none of
  // it is chat content and none of it is rendered in the transcript.
  let { bot }: { bot: BotRecord } = $props();

  // The fetch is lazy: a collapsed panel costs nothing, and Settings can hold
  // several bots. The workspace signal refreshes whatever already loaded.
  let open = $state(false);
  // svelte-ignore state_referenced_locally
  let dreamHourDraft = $state<number | undefined>(botDreamHour(bot));

  const bodyId = $derived(`bot-memory-body-${bot.id}`);
  const noteHeadingId = $derived(`bot-memory-note-title-${bot.id}`);
  const blockedExplanation = $derived(dreamBlockedExplanation(bot));
  const busy = $derived(app.botActionBusy === bot.id);
  const continuity = $derived(app.botContinuity(bot.id));
  const loading = $derived(app.botContinuityLoading(bot.id));
  const loadError = $derived(app.botContinuityError(bot.id));
  const saveError = $derived(app.botDreamHourError(bot.id));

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

      <BotMemoryProposals {bot} />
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
    font-size: 12px;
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
    font-size: 11px;
    font-weight: 650;
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }

  /* Version and last-dreamed time are plain text, never colour-only. */
  .bot-memory-note-meta {
    color: var(--muted);
    font-size: 12px;
  }

  /* The note is read-only; a bounded block keeps a long note from pushing the
     rest of Settings away while preserving its line breaks. */
  .bot-memory-refusals {
    margin: 6px 0 0;
    color: var(--muted);
    font-size: 12px;
  }

  .bot-memory-previous {
    margin-top: 8px;
    border-top: 1px dashed var(--border);
    padding-top: 8px;
  }

  .bot-memory-previous summary {
    cursor: pointer;
    color: var(--muted);
    font-size: 12px;
  }

  .bot-memory-note-text {
    max-height: 170px;
    margin: 0;
    overflow-y: auto;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    padding: 6px 8px;
    background: color-mix(in srgb, var(--surface-raised) 60%, transparent);
    font-size: 12px;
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
    font-size: 11px;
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
