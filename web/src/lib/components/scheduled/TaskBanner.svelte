<script lang="ts">
  import { CalendarClock } from '@lucide/svelte';
  import type { ScheduledTask } from '../../api';
  import { formatNextRun, stateLabel } from '../../scheduled';

  type Props = { task: ScheduledTask };
  let { task }: Props = $props();

  const next = $derived(formatNextRun(task.next_run_at_ms, task.timezone));
</script>

<div class="task-banner" role="status">
  <CalendarClock class="icon" aria-hidden="true" />
  <div class="task-banner-copy">
    <strong>Scheduled task · {task.title}</strong>
    <p>
      {stateLabel(task.state)} · {task.schedule_summary} · Next run {next} ({task.timezone}).
      Scheduled runs use the task instructions and the last successful findings, not this chat's earlier messages or attachments.
    </p>
  </div>
  <a class="btn btn--secondary" href="#/scheduled/{encodeURIComponent(task.id)}">Open task</a>
</div>

<style>
  .task-banner {
    display: flex;
    align-items: center;
    gap: 12px;
    margin: 10px 16px 0;
    padding: 10px 14px;
    border: 1px solid var(--border);
    border-radius: 12px;
    background: var(--surface-raised);
  }

  .task-banner-copy {
    flex: 1;
    min-width: 0;
  }

  .task-banner-copy strong {
    display: block;
    font-size: 13px;
  }

  .task-banner-copy p {
    margin: 2px 0 0;
    font-size: 12px;
    color: var(--text-muted);
  }
</style>
