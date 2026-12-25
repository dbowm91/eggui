<script lang="ts">
  import { onMount } from 'svelte';
  import type { BotRecord, BotWakeRecord } from '../../api';
  import { app } from '../../app-state.svelte';
  import {
    botIdleWakeStreak,
    botWakeCap,
    botWakeCapMax,
    botWakeCapMin,
    botWakesToday,
    canWake,
    wakeBlockedExplanation
  } from '../../bots-state.svelte';
  import { formatAbsoluteTimestamp, formatDayDivider } from '../../format';
  import Button from '../ui/Button.svelte';

  // The Settings wake panel. It shows the schedule, the daily cap and
  // the recent history; the history refreshes on the workspace signal through
  // the bots state module, never on a timer.
  let { bot }: { bot: BotRecord } = $props();

  const blockedExplanation = $derived(wakeBlockedExplanation(bot));
  const busy = $derived(app.botActionBusy === bot.id);
  const rows = $derived(app.botWakes(bot.id));
  const loading = $derived(app.botWakesLoading(bot.id));
  const historyError = $derived(app.botWakesError(bot.id));
  const wakesToday = $derived(botWakesToday(bot));
  const wakeCap = $derived(botWakeCap(bot));
  const idleStreak = $derived(botIdleWakeStreak(bot));
  const retryFailures = $derived(
    typeof bot.wake_consecutive_failures === 'number' &&
      Number.isFinite(bot.wake_consecutive_failures) &&
      bot.wake_consecutive_failures > 0
      ? Math.trunc(bot.wake_consecutive_failures)
      : 0
  );
  const retryAt = $derived(
    typeof bot.wake_paused_until_ms === 'number' && Number.isFinite(bot.wake_paused_until_ms)
      ? bot.wake_paused_until_ms
      : null
  );
  const capSaveError = $derived(app.botWakeCapError(bot.id));
  const nextWake = $derived(
    bot.next_wake_at_ms === null || bot.next_wake_at_ms === undefined
      ? 'No wake scheduled'
      : `Next wake ${formatDayDivider(bot.next_wake_at_ms)}`
  );

  // The draft starts from the row the panel opened with; a refused save
  // restores it from the stored cap so the field never keeps a bad value.
  // svelte-ignore state_referenced_locally
  let wakeCapDraft = $state<number | undefined>(botWakeCap(bot));

  async function saveWakeCap(event: SubmitEvent) {
    event.preventDefault();
    if (wakeCapDraft === undefined) return;
    const saved = await app.setBotWakeCap(bot.id, wakeCapDraft);
    if (!saved) wakeCapDraft = botWakeCap(bot);
  }

  // The panel opens with the bot row; the fetch is on demand and bounded.
  onMount(() => {
    void app.loadBotWakes(bot.id);
  });

  const triggerLabels: Record<string, string> = {
    timer: 'Timer',
    standing: 'Standing work',
    task: 'Task',
    notification: 'Notification',
    owner: 'Owner message',
    manual: 'Manual',
    dream: 'Dream'
  };

  const stateLabels: Record<string, string> = {
    queued: 'Queued',
    claimed: 'Claimed',
    running: 'Running',
    completed: 'Completed',
    failed: 'Failed',
    cancelled: 'Cancelled',
    skipped: 'Skipped'
  };

  const WATCHDOG_FALLBACK =
    'The watchdog cancelled this wake because the run stopped responding.';

  function triggerLabel(trigger: string): string {
    return triggerLabels[trigger] ?? trigger;
  }

  function stateLabel(state: string): string {
    return stateLabels[state] ?? state;
  }

  /** A skip is explained in words; `budget` is the skip the owner can act on. */
  function boundedErrorDetail(detail: string): string {
    const characters = Array.from(detail.trim());
    return characters.length > 180
      ? `${characters.slice(0, 179).join('')}…`
      : characters.join('');
  }

  function errorLabel(wake: BotWakeRecord): string {
    if (isWatchdogCancellation(wake)) {
      // The server writes a readable sentence for a watchdog cancellation; the
      // fallback keeps the label meaningful when an older row has no message.
      return boundedErrorDetail(wake.error_message?.trim() || WATCHDOG_FALLBACK);
    }
    if (wake.error_code === 'budget') {
      return wake.error_message
        ? `Out of budget: ${boundedErrorDetail(wake.error_message)}`
        : 'Out of budget: no allowance remained for this wake.';
    }
    return boundedErrorDetail(wake.error_message ?? wake.error_code ?? '');
  }

  /**
   * A running wake holds a lease that its dispatch extends with a
   * heartbeat. The heartbeat is the newest evidence of life, so it measures the
   * run better than the start; an older payload has no heartbeat.
   */
  function runningDuration(wake: BotWakeRecord): string {
    if (wake.state !== 'running') return '';
    const since = wake.heartbeat_at_ms ?? wake.started_at_ms;
    if (since === null || since === undefined) return '';
    const elapsedMs = Math.max(0, Date.now() - since);
    if (elapsedMs < 60_000) return 'running for less than a minute';
    const minutes = Math.floor(elapsedMs / 60_000);
    return `running for ${minutes} ${minutes === 1 ? 'minute' : 'minutes'}`;
  }

  /** A watchdog cancellation is a failed wake with the watchdog error code. */
  function isWatchdogCancellation(wake: BotWakeRecord): boolean {
    return wake.state === 'failed' && wake.error_code === 'watchdog';
  }

  /** Keep a history row compact; the full reason stays in the title attribute. */
  function truncatedReason(reason: string): string {
    const characters = Array.from(reason.trim());
    return characters.length > 120 ? `${characters.slice(0, 119).join('')}…` : characters.join('');
  }

  async function wakeNow() {
    if (!canWake(bot)) return;
    await app.wakeBot(bot.id);
  }
</script>

<section class="bot-wake-panel" aria-label="Wakes for {bot.name}" data-bot-wake-panel={bot.id}>
  <div class="bot-wake-summary">
    <span class="bot-wake-next">{nextWake}</span>
    <span class="bot-wake-count">Wakes today {wakesToday} / {wakeCap}</span>
    <Button
      variant="secondary"
      size="sm"
      label="Wake now for {bot.name}"
      title={blockedExplanation || undefined}
      disabled={busy || !canWake(bot)}
      onclick={() => void wakeNow()}
    >
      Wake now
    </Button>
  </div>
  {#if blockedExplanation}
    <p class="hint bot-wake-blocked">{blockedExplanation}</p>
  {/if}

  <form class="bot-wake-cap" onsubmit={(event) => void saveWakeCap(event)} novalidate>
    <label class="field">
      <span>Daily wake ceiling</span>
      <input
        class="input"
        type="number"
        min={botWakeCapMin}
        max={botWakeCapMax}
        step="1"
        inputmode="numeric"
        aria-label="Daily wake ceiling for {bot.name}"
        bind:value={wakeCapDraft}
        disabled={busy}
      />
    </label>
    <Button
      variant="secondary"
      size="sm"
      type="submit"
      label="Save daily wake ceiling for {bot.name}"
      disabled={busy || wakeCapDraft === undefined}
    >
      {busy ? 'Saving…' : 'Save'}
    </Button>
    <p class="hint bot-wake-cap-hint">Wakes per local day, 1–288. A new bot starts at 288.</p>
  </form>
  {#if capSaveError}
    <p class="error-text" role="alert">{capSaveError}</p>
  {/if}
  {#if idleStreak > 0}
    <p class="hint bot-wake-idle">Idle backoff ×{idleStreak} — the next check is delayed because recent wakes did no work.</p>
  {/if}
  {#if retryFailures > 0}
    <p class="hint bot-wake-retry" data-wake-retry-failures={retryFailures}>
      {#if retryAt !== null}
        Wake retry failures: {retryFailures} · next retry {formatAbsoluteTimestamp(retryAt)}
      {:else if bot.state === 'paused'}
        Automatic wake retries paused after {retryFailures} consecutive failures.
      {:else}
        Consecutive wake failures: {retryFailures}
      {/if}
    </p>
  {/if}

  <div class="bot-wake-history">
    <p class="bot-wake-heading">Recent wakes</p>
    {#if historyError}
      <p class="error-text" role="alert">{historyError}</p>
    {/if}
    {#if loading && !rows.length}
      <p class="hint">Loading wakes…</p>
    {:else if !rows.length}
      {#if !historyError}
        <p class="hint">No wakes yet.</p>
      {/if}
    {:else}
      <ul class="bot-wake-list" aria-label="Recent wakes for {bot.name}">
        {#each rows as wake (wake.id)}
          {@const running = runningDuration(wake)}
          {@const watchdog = isWatchdogCancellation(wake)}
          {@const error = errorLabel(wake)}
          <li
            class="bot-wake-row"
            class:is-failed={wake.state === 'failed'}
            class:is-skipped={wake.state === 'skipped'}
            data-wake-id={wake.id}
            data-wake-state={wake.state}
            data-wake-watchdog={watchdog ? 'true' : undefined}
          >
            <time class="bot-wake-time" datetime={new Date(wake.created_at_ms).toISOString()}>
              {formatAbsoluteTimestamp(wake.created_at_ms)}
            </time>
            <span class="bot-wake-trigger">{triggerLabel(wake.trigger)}</span>
            <span class="badge bot-wake-state">{stateLabel(wake.state)}</span>
            {#if watchdog}
              <span class="badge badge--warning bot-wake-watchdog">Watchdog</span>
            {/if}
            {#if running}
              <span class="bot-wake-running">{running}</span>
            {/if}
            <span class="bot-wake-reason" title={wake.reason}>{truncatedReason(wake.reason)}</span>
            {#if wake.error_code}
              <span class="bot-wake-error-code">Error code: {wake.error_code}</span>
            {/if}
            {#if error}
              <span class="bot-wake-error">{error}</span>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </div>
</section>

<style>
  .bot-wake-panel {
    display: grid;
    gap: 6px;
    min-width: 0;
    border-top: 1px solid var(--border);
    padding-top: 8px;
  }

  .bot-wake-summary {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 12px;
    min-width: 0;
  }

  .bot-wake-next,
  .bot-wake-count {
    color: var(--muted);
    font-size: var(--fs-md);
  }

  .bot-wake-next {
    color: var(--text);
  }

  .bot-wake-summary > :global(.btn) {
    margin-left: auto;
  }

  .bot-wake-blocked {
    margin: 0;
  }

  .bot-wake-cap {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: 4px 12px;
    min-width: 0;
  }

  .bot-wake-cap .field {
    width: min(100%, 140px);
    max-width: 140px;
  }

  .bot-wake-cap .field .input {
    max-width: 140px;
  }

  .bot-wake-cap-hint {
    flex-basis: 100%;
    margin: 0;
  }

  .bot-wake-idle,
  .bot-wake-retry {
    margin: 0;
  }

  .bot-wake-history {
    display: grid;
    gap: 4px;
    min-width: 0;
  }

  .bot-wake-heading {
    margin: 0;
    color: var(--muted);
    font-size: var(--fs-md);
    font-weight: 650;
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }

  .bot-wake-list {
    display: grid;
    gap: 4px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .bot-wake-row {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 2px 8px;
    min-width: 0;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    padding: 3px 4px;
  }

  /* Failed and skipped rows carry a text badge; the border is an extra cue. */
  .bot-wake-row.is-failed,
  .bot-wake-row.is-skipped {
    border-style: dashed;
    border-color: var(--border);
  }

  .bot-wake-time,
  .bot-wake-trigger {
    color: var(--muted);
    font-size: var(--fs-md);
    white-space: nowrap;
  }

  .bot-wake-trigger {
    color: var(--text);
  }

  /* Elapsed time is measured from the latest heartbeat. */
  .bot-wake-running {
    color: var(--muted);
    font-size: var(--fs-md);
    white-space: nowrap;
  }

  .bot-wake-reason {
    flex: 1 1 140px;
    min-width: 0;
    overflow: hidden;
    font-size: var(--fs-md);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bot-wake-error-code {
    color: var(--warning);
    font-size: var(--fs-md);
  }

  .bot-wake-error {
    flex-basis: 100%;
    color: var(--warning);
    font-size: var(--fs-md);
  }
</style>
