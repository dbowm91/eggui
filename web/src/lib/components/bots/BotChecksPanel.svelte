<script lang="ts">
  import { onMount } from 'svelte';
  import type { BotCheck, BotCheckRun, BotRecord } from '../../api';
  import { app } from '../../app-state.svelte';
  import { confirmDialog } from '../../confirm.svelte';
  import { formatAbsoluteTimestamp } from '../../format';
  import Button from '../ui/Button.svelte';

  // Bots M011: the Settings checks panel. A check is a script the bot owns and
  // EggUI runs in its offline check VM; the panel lists and manages the checks,
  // the script preview is read-only and the bot edits it through its tool.
  let { bot }: { bot: BotRecord } = $props();

  const rows = $derived(app.botChecks(bot.id));
  const loading = $derived(app.botChecksLoading(bot.id));
  const loadError = $derived(app.botChecksError(bot.id));

  /** The excerpt is already bounded by the server; the panel keeps it short. */
  const excerptLimit = 400;

  const conditionLabels: Record<string, string> = {
    nonzero: 'Non-zero exit',
    changed: 'Output changed',
    always: 'Always'
  };

  onMount(() => {
    void app.loadBotChecks(bot.id);
  });

  function intervalLabel(seconds: number): string {
    const total = Number.isFinite(seconds) ? Math.max(0, Math.trunc(seconds)) : 0;
    if (total >= 3600 && total % 3600 === 0) {
      const hours = total / 3600;
      return `every ${hours} ${hours === 1 ? 'hour' : 'hours'}`;
    }
    const minutes = Math.max(1, Math.round(total / 60));
    return `every ${minutes} ${minutes === 1 ? 'minute' : 'minutes'}`;
  }

  function conditionLabel(condition: string): string {
    return conditionLabels[condition] ?? condition;
  }

  function nextRunLabel(check: BotCheck): string {
    if (check.next_run_at_ms === null || check.next_run_at_ms === undefined) {
      return 'No run scheduled';
    }
    return `Next run ${formatAbsoluteTimestamp(check.next_run_at_ms)}`;
  }

  /** The newest run's outcome, exit code and start time in one sentence. */
  function lastRunLabel(check: BotCheck): string {
    const run = check.last_run;
    if (!run) {
      return check.last_run_at_ms === null || check.last_run_at_ms === undefined
        ? 'No runs yet'
        : `Last run ${formatAbsoluteTimestamp(check.last_run_at_ms)}`;
    }
    const exit = run.exit_code === null ? '' : ` · exit ${run.exit_code}`;
    return `Last run ${run.outcome}${exit} · ${formatAbsoluteTimestamp(run.started_at_ms)}`;
  }

  /** A failed or skipped run explains itself; a matched or quiet run does not. */
  function runErrorLabel(run: BotCheckRun | null): string {
    if (!run) return '';
    if (run.outcome === 'skipped') return run.error_message?.trim() ?? '';
    if (run.outcome !== 'failed') return '';
    return (
      run.error_message?.trim()
      || (run.error_code ? `The check failed (${run.error_code}).` : 'The check did not complete.')
    );
  }

  /** A digest identifies output without showing it; twelve characters are plenty. */
  function shortDigest(digest: string | null): string {
    if (!digest) return '';
    return digest.length > 12 ? `${digest.slice(0, 12)}…` : digest;
  }

  function boundedExcerpt(run: BotCheckRun | null): string {
    const text = run?.output_excerpt?.trim() ?? '';
    if (!text) return '';
    const characters = Array.from(text);
    return characters.length > excerptLimit
      ? `${characters.slice(0, excerptLimit - 1).join('')}…`
      : characters.join('');
  }

  async function toggleState(check: BotCheck) {
    const state = check.state === 'active' ? 'paused' : 'active';
    await app.patchBotCheck(bot.id, check.id, { state });
  }

  async function deleteCheck(check: BotCheck) {
    const confirmed = await confirmDialog.ask({
      title: `Delete check “${check.name}”?`,
      message: `This removes the check and its run history. ${bot.name} can create it again with its check tool.`,
      confirmLabel: 'Delete check',
      danger: true
    });
    if (confirmed) await app.deleteBotCheck(bot.id, check.id);
  }
</script>

<section class="bot-checks" aria-label="Checks for {bot.name}" data-bot-checks={bot.id}>
  <p class="bot-checks-heading">Checks</p>
  <p class="hint">A Python check runs as a program: it can call fetch and memory_search through tool(), up to 8 rounds per run.</p>

  {#if loadError}
    <p class="error-text" role="alert">{loadError}</p>
    <div class="bot-checks-retry">
      <Button
        variant="secondary"
        size="sm"
        label="Retry loading checks for {bot.name}"
        disabled={loading}
        onclick={() => void app.loadBotChecks(bot.id)}
      >
        {loading ? 'Retrying…' : 'Retry'}
      </Button>
    </div>
  {:else if loading && !rows.length}
    <p class="hint">Loading checks…</p>
  {:else if !rows.length}
    <p class="hint">No checks yet. Ask the bot to create one.</p>
  {:else}
    <ul class="bot-check-list" aria-label="Checks for {bot.name}">
      {#each rows as check (check.id)}
        {@const busy = app.botCheckBusy(check.id)}
        {@const actionError = app.botCheckActionError(check.id)}
        {@const excerpt = boundedExcerpt(check.last_run)}
        {@const runError = runErrorLabel(check.last_run)}
        <li
          class="bot-check-row"
          class:is-paused={check.state === 'paused'}
          data-check-id={check.id}
          data-check-state={check.state}
          data-check-condition={check.condition}
          data-run-outcome={check.last_run?.outcome ?? ''}
        >
          <div class="bot-check-head">
            <span class="bot-check-name">{check.name}</span>
            <span class="badge bot-check-state">{check.state === 'active' ? 'Active' : 'Paused'}</span>
            <span class="bot-check-schedule">
              {intervalLabel(check.interval_seconds)} · {conditionLabel(check.condition)}
            </span>
          </div>

          <div class="bot-check-meta">
            <span class="bot-check-runtime">
              {check.language === 'python' ? 'Python' : 'sh'} · network {check.network === 'nat' ? 'on' : 'off'}
            </span>
            <span class="bot-check-run">{lastRunLabel(check)}</span>
            <span class="bot-check-next">{nextRunLabel(check)}</span>
            {#if check.last_output_digest}
              <span class="bot-check-digest" title={check.last_output_digest}>
                Digest {shortDigest(check.last_output_digest)}
              </span>
            {/if}
          </div>

          {#if runError}
            <p class="bot-check-error">{runError}</p>
          {/if}

          {#if excerpt}
            <pre class="bot-check-excerpt" aria-label="Last output for {check.name}">{excerpt}</pre>
          {/if}

          {#if actionError}
            <p class="error-text" role="alert">{actionError}</p>
          {/if}

          <div class="bot-check-actions">
            <Button
              variant="secondary"
              size="sm"
              label="Run now {check.name}"
              disabled={busy !== ''}
              onclick={() => void app.runBotCheck(bot.id, check.id)}
            >
              {busy === 'run' ? 'Running…' : 'Run now'}
            </Button>
            <Button
              variant="secondary"
              size="sm"
              label={check.state === 'active' ? `Pause check ${check.name}` : `Resume check ${check.name}`}
              disabled={busy !== ''}
              onclick={() => void toggleState(check)}
            >
              {check.state === 'active' ? 'Pause' : 'Resume'}
            </Button>
            <Button
              variant="danger"
              size="sm"
              label="Delete check {check.name}"
              disabled={busy !== ''}
              onclick={() => void deleteCheck(check)}
            >
              Delete
            </Button>
          </div>

          <details class="bot-check-script">
            <summary>Script · {check.script_path}</summary>
            {#if check.script}
              <pre class="bot-check-script-text" aria-label="Script for {check.name}">{check.script}</pre>
              <div class="bot-check-script-actions">
                <Button
                  variant="ghost"
                  size="sm"
                  label="Copy script for {check.name}"
                  onclick={() => void app.copyMessage(check.script ?? '')}
                >
                  Copy
                </Button>
              </div>
            {:else}
              <p class="hint">The script is not available.</p>
            {/if}
          </details>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .bot-checks {
    display: grid;
    gap: 6px;
    min-width: 0;
    border-top: 1px solid var(--border);
    padding-top: 8px;
  }

  .bot-checks-heading {
    margin: 0;
    color: var(--muted);
    font-size: var(--fs-sm);
    font-weight: 650;
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }

  .bot-checks-retry {
    display: flex;
  }

  .bot-check-list {
    display: grid;
    gap: 6px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .bot-check-row {
    display: grid;
    gap: 5px;
    min-width: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    padding: 6px 8px;
  }

  /* A paused check is muted; the text badge still carries the state. */
  .bot-check-row.is-paused .bot-check-name,
  .bot-check-row.is-paused .bot-check-schedule {
    color: var(--muted);
  }

  .bot-check-head {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 2px 8px;
    min-width: 0;
  }

  .bot-check-name {
    overflow: hidden;
    font-weight: 650;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bot-check-schedule {
    color: var(--muted);
    font-size: var(--fs-md);
  }

  .bot-check-meta {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 2px 12px;
    min-width: 0;
    color: var(--muted);
    font-size: var(--fs-md);
  }

  .bot-check-run {
    color: var(--text);
  }

  .bot-check-digest {
    font-family: var(--font-mono);
    font-size: var(--fs-sm);
  }

  .bot-check-error {
    margin: 0;
    color: var(--warning);
    font-size: var(--fs-md);
  }

  .bot-check-excerpt,
  .bot-check-script-text {
    max-height: 180px;
    margin: 0;
    overflow: auto;
    border-radius: var(--radius-sm);
    background: var(--surface);
    padding: 6px 8px;
    font: var(--fs-sm)/1.5 var(--font-mono);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .bot-check-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .bot-check-script {
    min-width: 0;
  }

  .bot-check-script > summary {
    color: var(--muted);
    font-size: var(--fs-md);
    cursor: pointer;
  }

  .bot-check-script > summary:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: 2px;
  }

  .bot-check-script-text {
    margin-top: 6px;
  }

  .bot-check-script-actions {
    display: flex;
    margin-top: 4px;
  }
</style>
