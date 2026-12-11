<script lang="ts">
  import { pageRefreshModelFor, removePageRefreshSchedule, refreshOutcomeLabel, refreshPage, rememberPageRefreshModel, schedulePageRefresh, type PageDetail, type PageRefreshModel } from '../../space-api';
  import { app } from '../../app-state.svelte';

  let {
    page,
    autoApplyBusy = false,
    onAutoApply
  }: {
    page: PageDetail;
    autoApplyBusy?: boolean;
    onAutoApply: (enabled: boolean) => Promise<boolean>;
  } = $props();

  let refreshBusy = $state(false);
  let scheduleBusy = $state(false);
  let autoApplySaving = $state(false);
  let message = $state('');
  let error = $state('');
  let runId = $state<string | null>(null);
  let knownTaskId = $state<string | null>(null);
  let actionPageId = $state<string | null>(null);

  $effect(() => {
    if (page.id !== actionPageId) {
      actionPageId = page.id;
      message = '';
      error = '';
      runId = null;
      knownTaskId = null;
    }
  });

  function messageOf(cause: unknown, fallback: string): string {
    return cause instanceof Error && cause.message ? cause.message : fallback;
  }

  /** The model a refresh run uses. The owner's current selection wins, then the
   * model this page last refreshed with, then the saved default model. */
  function currentModel(): PageRefreshModel | null {
    const connectionId = app.selectedConnectionId.trim();
    const modelId = app.selectedModelId.trim();
    if (connectionId && modelId) return { connectionId, modelId };
    const remembered = pageRefreshModelFor(page.id);
    if (remembered) return remembered;
    const separator = app.defaultModel.indexOf(':');
    if (separator > 0) {
      const fallbackConnection = app.defaultModel.slice(0, separator).trim();
      const fallbackModel = app.defaultModel.slice(separator + 1).trim();
      if (fallbackConnection && fallbackModel) return { connectionId: fallbackConnection, modelId: fallbackModel };
    }
    return null;
  }

  async function refreshNow() {
    const model = currentModel();
    if (!model) {
      error = 'Choose a model before refreshing this page.';
      message = '';
      return;
    }
    refreshBusy = true;
    error = '';
    message = '';
    runId = null;
    try {
      const result = await refreshPage(page.id, model);
      rememberPageRefreshModel(page.id, model);
      message = 'Refresh enqueued.';
      runId = result.run_id;
    } catch (cause) {
      error = messageOf(cause, 'The refresh request was refused.');
    } finally {
      refreshBusy = false;
    }
  }

  async function schedule() {
    const model = currentModel();
    if (!model) {
      error = 'Choose a model before scheduling this page refresh.';
      message = '';
      return;
    }
    scheduleBusy = true;
    error = '';
    message = '';
    try {
      const result = await schedulePageRefresh(page.id, model);
      rememberPageRefreshModel(page.id, model);
      knownTaskId = result.task_id;
      message = 'Scheduled refresh task created.';
    } catch (cause) {
      error = messageOf(cause, 'The scheduled refresh could not be created.');
    } finally {
      scheduleBusy = false;
    }
  }

  async function removeSchedule() {
    scheduleBusy = true;
    error = '';
    message = '';
    try {
      await removePageRefreshSchedule(page.id);
      knownTaskId = null;
      message = 'Scheduled refresh removed.';
    } catch (cause) {
      error = messageOf(cause, 'The scheduled refresh could not be removed.');
    } finally {
      scheduleBusy = false;
    }
  }

  async function toggleAutoApply(event: Event) {
    const enabled = (event.currentTarget as HTMLInputElement).checked;
    autoApplySaving = true;
    error = '';
    try {
      if (!(await onAutoApply(enabled))) error = 'The auto-apply setting could not be changed.';
    } finally {
      autoApplySaving = false;
    }
  }
</script>

<section class="page-refresh" aria-labelledby="page-refresh-title">
  <div class="page-refresh-heading">
    <div>
      <h2 id="page-refresh-title">Refresh</h2>
      <p>Last refreshed: {page.last_refresh_at_ms === null ? 'Never' : new Date(page.last_refresh_at_ms).toLocaleString()}</p>
      <p>Last outcome: {refreshOutcomeLabel(page)}</p>
    </div>
    <div class="page-refresh-actions">
      <button type="button" disabled={refreshBusy} onclick={() => void refreshNow()}>{refreshBusy ? 'Refreshing…' : 'Refresh now'}</button>
      <button type="button" disabled={scheduleBusy} onclick={() => void schedule()}>{scheduleBusy ? 'Scheduling…' : 'Schedule refresh'}</button>
      <button type="button" disabled={scheduleBusy} onclick={() => void removeSchedule()}>Remove schedule</button>
    </div>
  </div>
  {#if knownTaskId}<p class="page-refresh-meta">Task created in this session: <code>{knownTaskId}</code></p>{/if}
  {#if message}<p class="page-refresh-message" role="status">{message}{#if runId} <a href={'/api/v1/runs/' + encodeURIComponent(runId)} target="_blank" rel="noreferrer">Open run {runId}</a>{/if}</p>{/if}
  {#if error}<p class="page-refresh-error" role="alert">{error}</p>{/if}
  <label class="page-auto-apply">
    <input type="checkbox" checked={page.auto_apply} disabled={autoApplyBusy || autoApplySaving} onchange={toggleAutoApply} />
    <span><strong>Auto-apply</strong> · {page.auto_apply ? 'On' : 'Off'}<small>Only bounded changes are auto-applied. Large changes and heading removals stay pending for review.</small></span>
  </label>
  <p class="page-refresh-note">Scheduled refresh depends on the global refresh switch. A server refusal is shown above; this control never reports a refused task as scheduled. Existing schedule status is not included in the page API.</p>
  {#if !app.spaceRefreshEnabled}
    <p class="page-refresh-switch-off">Scheduled refresh is off globally. Enable 'Allow scheduled page refresh' in Settings to let a scheduled refresh run; 'Refresh now' works either way.</p>
  {/if}
</section>

<style>
  .page-refresh { min-width: 0; padding: .75rem; border: 1px solid var(--border, rgba(127,127,127,.24)); border-radius: .55rem; }
  .page-refresh-heading { display: flex; justify-content: space-between; align-items: flex-start; gap: .75rem; }
  .page-refresh h2 { margin: 0 0 .3rem; font-size: var(--fs-lg); }
  .page-refresh-heading p, .page-refresh-meta, .page-refresh-note { margin: .15rem 0; color: var(--text-muted, #888); font-size: var(--fs-md); }
  .page-refresh-actions { display: flex; gap: .35rem; flex-wrap: wrap; justify-content: flex-end; }
  .page-refresh button { border: 1px solid var(--border, rgba(127,127,127,.3)); border-radius: .35rem; padding: .35rem .5rem; color: inherit; background: var(--surface-hover, transparent); cursor: pointer; font-size: var(--fs-md); }
  .page-refresh button:disabled { opacity: .55; cursor: not-allowed; }
  .page-refresh-message, .page-refresh-error { margin: .45rem 0; font-size: var(--fs-md); }
  .page-refresh-error { color: var(--danger, #b33); }
  .page-refresh-message a { margin-left: .3rem; color: inherit; }
  .page-auto-apply { display: flex; align-items: flex-start; gap: .45rem; margin-top: .55rem; font-size: var(--fs-md); }
  .page-auto-apply span { display: grid; gap: .15rem; }
  .page-auto-apply small { color: var(--text-muted, #888); }
  .page-refresh-note { margin-top: .45rem; }
  .page-refresh-switch-off { margin: .35rem 0 0; color: var(--text-muted, #888); font-size: var(--fs-md); }
</style>
