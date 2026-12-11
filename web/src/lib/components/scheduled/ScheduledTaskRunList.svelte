<script lang="ts">
  import { ExternalLink, LoaderCircle } from '@lucide/svelte';
  import type { ScheduledTaskRun } from '../../api';
  import { formatDuration, runStatusLabel, triggerLabel } from '../../scheduled';

  type Props = {
    runs: ScheduledTaskRun[];
    loading: boolean;
    onOpenChat: (conversationId: string) => void;
  };

  let { runs, loading, onOpenChat }: Props = $props();

  function statusClass(status: ScheduledTaskRun['status']): string {
    switch (status) {
      case 'completed':
        return 'badge badge--success';
      case 'running':
        return 'badge badge--accent';
      case 'failed':
      case 'interrupted':
        return 'badge badge--danger';
      case 'skipped':
        return 'badge badge--warning';
      default:
        return 'badge';
    }
  }

  function summary(run: ScheduledTaskRun): string {
    if (run.status === 'running') return 'This run is in progress.';
    if (run.findings && run.findings.trim()) return run.findings.trim();
    if (run.error_message) return run.error_message;
    return 'No findings were recorded.';
  }

  function timeLabel(run: ScheduledTaskRun) {
    return new Date(run.started_at_ms).toLocaleString(undefined, {
      timeZone: run.timezone,
      dateStyle: 'medium',
      timeStyle: 'short'
    });
  }
</script>

{#if loading}
  <p class="run-list-status"><LoaderCircle class="icon-sm spin" aria-hidden="true" /> Loading run history…</p>
{:else if runs.length === 0}
  <p class="run-list-status">No runs yet. Use “Run now” to try it immediately.</p>
{:else}
  <ol class="run-list">
    {#each runs as run (run.id)}
      <li class="run-row">
        <div class="run-row-head">
          <span class={statusClass(run.status)}>{runStatusLabel(run.status)}</span>
          <span class="run-row-time">{timeLabel(run)}</span>
          <span class="run-row-meta">{triggerLabel(run.trigger)} · {formatDuration(run.started_at_ms, run.finished_at_ms)}</span>
        </div>
        <p class="run-row-summary">{summary(run)}</p>
        {#if run.missed_count > 0}
          <p class="run-row-meta">Coalesced {run.missed_count} missed occurrence{run.missed_count === 1 ? '' : 's'}.</p>
        {/if}
        <div class="run-row-actions">
          {#if run.conversation_id && run.run_id}
            <button type="button" class="btn btn--ghost run-open" onclick={() => onOpenChat(run.conversation_id!)}>
              <ExternalLink class="icon-sm" aria-hidden="true" /> Open chat
            </button>
          {/if}
          {#if run.error_code && run.status !== 'completed'}
            <span class="run-row-code">{run.error_code}</span>
          {/if}
        </div>
      </li>
    {/each}
  </ol>
{/if}

<style>
  .run-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 8px;
  }

  .run-row {
    border: 1px solid var(--border);
    border-radius: 10px;
    padding: 10px 12px;
    display: grid;
    gap: 6px;
  }

  .run-row-head {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .run-row-time {
    font-size: var(--fs-md);
    color: var(--text-muted);
  }

  .run-row-meta {
    font-size: var(--fs-md);
    color: var(--text-muted);
  }

  .run-row-summary {
    margin: 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .run-row-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .run-open {
    padding: 4px 8px;
    font-size: var(--fs-md);
  }

  .run-row-code {
    font-family: var(--font-mono, monospace);
    font-size: var(--fs-sm);
    color: var(--text-muted);
  }

  .run-list-status {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--text-muted);
  }

  .spin {
    animation: run-list-spin 1s linear infinite;
  }

  @keyframes run-list-spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
