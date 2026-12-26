<script lang="ts">
  import { onMount } from 'svelte';
  import { CalendarClock, MoreHorizontal, Play, Plus, Square, Pause, Trash2, Pencil } from '@lucide/svelte';
  import { router } from '../../router.svelte';
  import { app } from '../../app-state.svelte';
  import { scheduledState } from '../../scheduled-state.svelte';
  import { confirmDialog } from '../../confirm.svelte';
  import {
    filterTasks,
    formatNextRun,
    formatRelativeTime,
    pauseReasonLabel,
    scheduleKindLabel,
    stateLabel
  } from '../../scheduled';
  import type { ScheduledTask } from '../../api';
  import ScheduledTaskEditor from './ScheduledTaskEditor.svelte';
  import ScheduledTaskRunList from './ScheduledTaskRunList.svelte';

  type Filter = 'all' | 'active' | 'paused' | 'needs_attention' | 'completed';

  let filter = $state<Filter>('all');
  let editorOpen = $state(false);
  let editorTask = $state<ScheduledTask | null>(null);
  let menuTaskId = $state<string | null>(null);
  let loaded = $state(false);

  const tasks = $derived(filterTasks(scheduledState.tasks, filter));
  const selected = $derived(
    scheduledState.selectedTask
      ?? (scheduledState.selectedTaskId
        ? scheduledState.tasks.find(task => task.id === scheduledState.selectedTaskId) ?? null
        : null)
  );
  const disabled = $derived(!app.scheduledTasksEnabled);
  const busy = $derived(scheduledState.actionBusy !== '');
  const browserTimezone = Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC';
  const defaultTimezone = $derived(app.taskTimezone || browserTimezone);

  onMount(() => {
    void scheduledState.load().then(() => {
      loaded = true;
      const route = router.route;
      if (route.name === 'scheduled' && route.taskId) void scheduledState.selectTask(route.taskId);
    });
  });

  $effect(() => {
    const route = router.route;
    if (route.name !== 'scheduled') return;
    if (!loaded) return;
    if (scheduledState.selectedTaskId !== route.taskId) {
      void scheduledState.selectTask(route.taskId);
    }
  });

  function openNew() {
    editorTask = null;
    editorOpen = true;
  }

  function openEdit(task: ScheduledTask) {
    editorTask = task;
    editorOpen = true;
    menuTaskId = null;
  }

  function closeEditor() {
    editorOpen = false;
    editorTask = null;
  }

  function selectTask(task: ScheduledTask) {
    menuTaskId = null;
    router.navigate(`/scheduled/${encodeURIComponent(task.id)}`);
    void scheduledState.selectTask(task.id);
  }

  async function togglePause(task: ScheduledTask) {
    menuTaskId = null;
    if (task.state === 'paused') await scheduledState.resume(task.id);
    else await scheduledState.pause(task.id);
  }

  async function runNow(task: ScheduledTask) {
    menuTaskId = null;
    await scheduledState.runNow(task.id);
  }

  async function stopRun(task: ScheduledTask) {
    menuTaskId = null;
    await scheduledState.stopRun(task.id);
  }

  async function remove(task: ScheduledTask) {
    menuTaskId = null;
    const confirmed = await confirmDialog.ask({
      title: 'Delete scheduled task?',
      message: `“${task.title}” and its run history will be deleted. Its chat is kept. An active run will be cancelled.`,
      confirmLabel: 'Delete task',
      danger: true
    });
    if (!confirmed) return;
    await scheduledState.remove(task.id);
    if (scheduledState.selectedTaskId === task.id) router.navigate('/scheduled');
  }

  function hasActiveRun(task: ScheduledTask): boolean {
    return scheduledState.runs.some(run => run.task_id === task.id && run.status === 'running');
  }

  function stateClass(state: ScheduledTask['state']): string {
    switch (state) {
      case 'active':
        return 'badge badge--success';
      case 'needs_attention':
        return 'badge badge--danger';
      case 'paused':
        return 'badge badge--warning';
      default:
        return 'badge';
    }
  }

  function openChat(conversationId: string) {
    router.navigate(`/chat/${encodeURIComponent(conversationId)}`);
  }
</script>

<div class="scheduled-page">
  <!-- A header here would be a second banner landmark beside the top bar. -->
  <div class="scheduled-header">
    <div>
      <h1>Scheduled</h1>
      <p class="scheduled-subtitle">Tasks run in this local server, even when no browser is open. The results wait for you here.</p>
    </div>
    <button type="button" class="btn btn--primary" onclick={openNew} disabled={disabled}>
      <Plus class="icon-sm" aria-hidden="true" /> New task
    </button>
  </div>

  {#if disabled}
    <div class="scheduled-banner" role="status">
      <CalendarClock class="icon" aria-hidden="true" />
      <div>
        <strong>Scheduled tasks are turned off</strong>
        <p>Existing tasks stay visible, editable and deletable, but nothing new starts. Turn them back on in <a href="#/settings/data">Settings</a>.</p>
      </div>
    </div>
  {/if}

  {#if !app.taskTimezone}
    <div class="scheduled-banner" role="status">
      <CalendarClock class="icon" aria-hidden="true" />
      <div>
        <strong>Scheduled tasks default to UTC</strong>
        <p>
          Choose a timezone so daily and weekly runs land at the right local time.
          <button type="button" class="scheduled-link" onclick={() => void app.useBrowserTimezone()}>
            Use {browserTimezone}
          </button>
        </p>
      </div>
    </div>
  {/if}

  {#if scheduledState.error}
    <p class="scheduled-error" role="alert">{scheduledState.error}</p>
  {/if}

  <div class="scheduled-filters" role="tablist" aria-label="Filter tasks">
    {#each [['all', 'All'], ['active', 'Active'], ['paused', 'Paused'], ['needs_attention', 'Needs attention'], ['completed', 'Completed']] as [value, label] (value)}
      <button
        type="button"
        role="tab"
        class="scheduled-filter"
        class:is-current={filter === value}
        aria-selected={filter === value}
        onclick={() => (filter = value as Filter)}
      >{label}</button>
    {/each}
  </div>

  {#if scheduledState.loading && scheduledState.tasks.length === 0}
    <p class="scheduled-empty">Loading tasks…</p>
  {:else if scheduledState.tasks.length === 0}
    <div class="scheduled-empty card">
      <CalendarClock class="icon" aria-hidden="true" />
      <h2>No scheduled tasks yet</h2>
      <p>Ask in a chat: “Check the Codex status page every hour and tell me only when a new reset is announced.”</p>
      <p>Or create one directly: a daily summary of a source you watch, or a weekday reminder at 09:00.</p>
      <button type="button" class="btn btn--primary" onclick={openNew} disabled={disabled}>Create a task</button>
    </div>
  {:else if tasks.length === 0}
    <p class="scheduled-empty">No tasks match this filter.</p>
  {:else}
    <ul class="scheduled-list">
      {#each tasks as task (task.id)}
        <li class="scheduled-row" class:is-needs-attention={task.state === 'needs_attention'}>
          <button type="button" class="scheduled-row-main" onclick={() => selectTask(task)}>
            <span class="scheduled-row-title">{task.title}</span>
            <span class="scheduled-row-meta">
              {task.schedule_summary} · {task.timezone}
            </span>
            <span class="scheduled-row-next">
              {#if task.next_run_at_ms !== null}
                Next {formatNextRun(task.next_run_at_ms, task.timezone)}
              {:else}
                {stateLabel(task.state)}
              {/if}
            </span>
            {#if task.state === 'needs_attention'}
              <span class="scheduled-row-warning">Needs attention · {pauseReasonLabel(task.pause_reason)}</span>
            {:else if task.pause_reason}
              <span class="scheduled-row-warning">{pauseReasonLabel(task.pause_reason)}</span>
            {/if}
            {#if task.last_success_at_ms}
              <span class="scheduled-row-meta">Last success {formatRelativeTime(task.last_success_at_ms)}</span>
            {/if}
          </button>
          <span class={stateClass(task.state)}>{stateLabel(task.state)}</span>
          <span class="scheduled-row-menu">
            <button
              type="button"
              class="btn btn--ghost btn--icon"
              aria-label="Task actions for {task.title}"
              aria-expanded={menuTaskId === task.id}
              onclick={() => (menuTaskId = menuTaskId === task.id ? null : task.id)}
            >
              <MoreHorizontal class="icon-sm" aria-hidden="true" />
            </button>
            {#if menuTaskId === task.id}
              <div class="scheduled-menu" role="menu">
                <button type="button" role="menuitem" onclick={() => openEdit(task)} disabled={busy}>
                  <Pencil class="icon-sm" aria-hidden="true" /> Edit
                </button>
                <button type="button" role="menuitem" onclick={() => void togglePause(task)} disabled={busy}>
                  {#if task.state === 'paused'}<Play class="icon-sm" aria-hidden="true" /> Resume{:else}<Pause class="icon-sm" aria-hidden="true" /> Pause{/if}
                </button>
                <button
                  type="button"
                  role="menuitem"
                  onclick={() => void runNow(task)}
                  disabled={disabled || task.state !== 'active' || busy}
                >
                  <Play class="icon-sm" aria-hidden="true" /> Run now
                </button>
                <button
                  type="button"
                  role="menuitem"
                  onclick={() => void stopRun(task)}
                  disabled={busy}
                >
                  <Square class="icon-sm" aria-hidden="true" /> Stop current run
                </button>
                <button type="button" role="menuitem" class="is-danger" onclick={() => void remove(task)} disabled={busy}>
                  <Trash2 class="icon-sm" aria-hidden="true" /> Delete
                </button>
              </div>
            {/if}
          </span>
        </li>
      {/each}
    </ul>
  {/if}

  {#if selected}
    <section class="card scheduled-detail" aria-labelledby="scheduled-detail-title">
      <header class="scheduled-detail-head">
        <div>
          <h2 id="scheduled-detail-title">{selected.title}</h2>
          <p class="scheduled-row-meta">{selected.schedule_summary} · {selected.timezone}</p>
        </div>
        <div class="scheduled-detail-actions">
          <button type="button" class="btn btn--secondary" onclick={() => openEdit(selected)} disabled={busy}>Edit</button>
          {#if selected.state === 'paused'}
            <button type="button" class="btn btn--secondary" onclick={() => void scheduledState.resume(selected.id)} disabled={busy}>Resume</button>
          {:else if selected.state !== 'completed'}
            <button type="button" class="btn btn--secondary" onclick={() => void scheduledState.pause(selected.id)} disabled={busy}>Pause</button>
          {/if}
          <button
            type="button"
            class="btn btn--primary"
            onclick={() => void scheduledState.runNow(selected.id)}
            disabled={disabled || selected.state !== 'active' || busy}
          >Run now</button>
        </div>
      </header>

      <div class="scheduled-detail-grid">
        <div>
          <h3>Instructions</h3>
          <p class="scheduled-instructions">{selected.instructions}</p>
          <p class="hint">A scheduled run sees these instructions and the last successful findings. It does not see this chat's earlier messages or attachments.</p>
        </div>
        <dl class="scheduled-facts">
          <div><dt>Repeat</dt><dd>{scheduleKindLabel(selected.schedule_kind)}</dd></div>
          <div><dt>Next run</dt><dd>{formatNextRun(selected.next_run_at_ms, selected.timezone)}</dd></div>
          <div><dt>Last successful</dt><dd>{selected.last_success_at_ms ? formatRelativeTime(selected.last_success_at_ms) : 'Never'}</dd></div>
          <div><dt>Model</dt><dd>{selected.model_id}</dd></div>
          <div><dt>Web search</dt><dd>{selected.web_search ? 'Allowed' : 'Off'}</dd></div>
          <div><dt>Notifications</dt><dd>{selected.notification_mode === 'always' ? 'Always' : 'Only when there is news'}</dd></div>
          <div><dt>Runs</dt><dd>{selected.run_count}</dd></div>
          {#if selected.conversation_id}
            <div><dt>Chat</dt><dd><button type="button" class="scheduled-link" onclick={() => openChat(selected.conversation_id!)}>Open the task chat</button></dd></div>
          {/if}
        </dl>
      </div>

      {#if hasActiveRun(selected) && selected.state === 'active'}
        <p class="scheduled-row-meta">A run is active. Pausing does not stop it; use “Stop current run”.</p>
      {/if}

      <h3>Run history</h3>
      <ScheduledTaskRunList
        runs={scheduledState.runs.filter(run => run.task_id === selected.id)}
        loading={scheduledState.runsLoading}
        onOpenChat={openChat}
      />
    </section>
  {/if}
</div>

<ScheduledTaskEditor
  open={editorOpen}
  task={editorTask}
  {defaultTimezone}
  onClose={closeEditor}
  onSaved={saved => {
    closeEditor();
    void scheduledState.selectTask(saved.id);
    router.navigate(`/scheduled/${encodeURIComponent(saved.id)}`);
  }}
/>

<style>
  .scheduled-page {
    max-width: 1080px;
    margin: 0 auto;
    padding: 24px 20px 60px;
    display: grid;
    align-content: start;
    gap: 18px;
  }

  .scheduled-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 16px;
    flex-wrap: wrap;
  }

  .scheduled-header h1 {
    margin: 0 0 4px;
    font-size: var(--fs-3xl);
  }

  .scheduled-subtitle {
    margin: 0;
    color: var(--text-muted);
  }

  .scheduled-banner {
    display: flex;
    gap: 12px;
    align-items: flex-start;
    padding: 14px 16px;
    border-radius: 12px;
    border: 1px solid var(--border);
    background: var(--surface-raised);
  }

  .scheduled-banner p {
    margin: 4px 0 0;
    color: var(--text-muted);
  }

  .scheduled-error {
    margin: 0;
    color: var(--danger, #8a1c1c);
  }

  .scheduled-filters {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .scheduled-filter {
    border: 1px solid var(--border);
    background: transparent;
    border-radius: 999px;
    padding: 5px 12px;
    font: inherit;
    color: var(--text-muted);
    cursor: pointer;
  }

  .scheduled-filter.is-current {
    background: var(--surface-raised);
    color: var(--text);
    font-weight: 600;
  }

  .scheduled-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 8px;
  }

  .scheduled-row {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: 12px;
  }

  .scheduled-row.is-needs-attention {
    border-color: var(--danger, #b42318);
  }

  .scheduled-row-main {
    flex: 1;
    display: grid;
    gap: 3px;
    text-align: left;
    background: none;
    border: none;
    padding: 0;
    font: inherit;
    color: inherit;
    cursor: pointer;
  }

  .scheduled-row-title {
    font-weight: 650;
  }

  .scheduled-row-meta {
    font-size: var(--fs-md);
    color: var(--text-muted);
  }

  .scheduled-row-next {
    font-size: var(--fs-md);
  }

  .scheduled-row-warning {
    font-size: var(--fs-md);
    color: var(--danger, #8a1c1c);
  }

  .scheduled-row-menu {
    position: relative;
  }

  .scheduled-menu {
    position: absolute;
    right: 0;
    top: calc(100% + 4px);
    z-index: 30;
    min-width: 190px;
    padding: 6px;
    border-radius: 10px;
    border: 1px solid var(--border);
    background: var(--surface);
    box-shadow: 0 12px 30px rgba(0, 0, 0, 0.18);
    display: grid;
    gap: 2px;
  }

  .scheduled-menu button {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 9px;
    border: none;
    border-radius: 8px;
    background: none;
    font: inherit;
    color: inherit;
    text-align: left;
    cursor: pointer;
  }

  .scheduled-menu button:hover:not(:disabled) {
    background: var(--surface-raised);
  }

  .scheduled-menu button.is-danger {
    color: var(--danger, #8a1c1c);
  }

  .scheduled-empty {
    display: grid;
    gap: 10px;
    justify-items: start;
    padding: 28px;
    color: var(--text-muted);
  }

  .scheduled-detail {
    padding: 18px;
    display: grid;
    gap: 16px;
  }

  .scheduled-detail-head {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }

  .scheduled-detail-head h2 {
    margin: 0 0 3px;
    font-size: var(--fs-2xl);
  }

  .scheduled-detail-actions {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }

  .scheduled-detail-grid {
    display: grid;
    grid-template-columns: minmax(0, 1.4fr) minmax(200px, 1fr);
    gap: 20px;
  }

  @media (max-width: 720px) {
    .scheduled-detail-grid {
      grid-template-columns: 1fr;
    }
  }

  .scheduled-detail h3 {
    margin: 0 0 6px;
    font-size: var(--fs-lg);
  }

  .scheduled-instructions {
    margin: 0 0 6px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .scheduled-facts {
    margin: 0;
    display: grid;
    gap: 6px;
  }

  .scheduled-facts div {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    font-size: var(--fs-base);
  }

  .scheduled-facts dt {
    color: var(--text-muted);
  }

  .scheduled-facts dd {
    margin: 0;
    text-align: right;
  }

  .scheduled-link {
    border: none;
    background: none;
    padding: 2px 0;
    min-height: 24px;
    font: inherit;
    color: var(--accent);
    cursor: pointer;
    text-decoration: underline;
  }
</style>
