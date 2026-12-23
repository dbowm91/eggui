<script lang="ts">
  import { Dialog } from 'bits-ui';
  import { onMount } from 'svelte';
  import type { ScheduledTask, ScheduledTaskInput, ScheduledTaskKind } from '../../api';
  import { app } from '../../app-state.svelte';
  import { toasts } from '../../toasts.svelte';
  import { scheduledState } from '../../scheduled-state.svelte';
  import {
    SCHEDULE_KINDS,
    WEEKDAY_LABELS,
    draftFromTask,
    emptyDraft,
    hasErrors,
    validateTaskDraft,
    weekdaysToMask,
    type TaskDraft,
    type TaskDraftErrors
  } from '../../scheduled';
  import { withoutStyle } from '../ui/props';

  type Props = {
    open: boolean;
    task: ScheduledTask | null;
    defaultTimezone: string;
    onClose: () => void;
    onSaved: (task: ScheduledTask) => void;
  };

  let { open, task, defaultTimezone, onClose, onSaved }: Props = $props();

  // The real default is applied by the open effect so the form follows the
  // current owner timezone without capturing the initial value here.
  let draft = $state<TaskDraft>(emptyDraft('UTC'));
  let errors = $state<TaskDraftErrors>({});
  let serverError = $state('');
  let busy = $state(false);
  let loadedFor = $state<string | null>(null);
  let timezoneOptions = $state<string[]>([]);

  const connections = $derived(app.connections);
  const models = $derived(draft.modelConnectionId ? (app.modelsByConnection[draft.modelConnectionId] ?? []) : []);
  const instructionsLength = $derived([...draft.instructions].length);
  const titleId = 'task-editor-title';

  onMount(() => {
    const intl = Intl as unknown as { supportedValuesOf?: (key: string) => string[] };
    try {
      timezoneOptions = intl.supportedValuesOf?.('timeZone') ?? [];
    } catch {
      timezoneOptions = [];
    }
    if (timezoneOptions.length === 0) {
      timezoneOptions = [defaultTimezone];
    } else if (!timezoneOptions.includes(defaultTimezone)) {
      timezoneOptions = [defaultTimezone, ...timezoneOptions];
    }
  });

  $effect(() => {
    const key = task ? task.id : `new:${open}`;
    if (!open) {
      loadedFor = null;
      return;
    }
    if (loadedFor === key) return;
    loadedFor = key;
    serverError = '';
    errors = {};
    busy = false;
    if (task) {
      draft = draftFromTask(task);
    } else {
      // Reuse the composer's current model choice when it is available.
      draft = emptyDraft(defaultTimezone);
      draft.modelConnectionId = app.selectedConnectionId || app.connections[0]?.id || '';
      draft.modelId = app.selectedConnectionId ? app.selectedModelId : '';
    }
    if (!draft.timezone) draft.timezone = defaultTimezone;
    if (!timezoneOptions.includes(draft.timezone)) timezoneOptions = [draft.timezone, ...timezoneOptions];
    if (draft.modelConnectionId && !draft.modelId) {
      void app.loadModels(draft.modelConnectionId).catch(() => undefined);
    }
  });

  $effect(() => {
    if (!draft.modelConnectionId) return;
    void app.loadModels(draft.modelConnectionId).catch(() => undefined);
  });

  function update<K extends keyof TaskDraft>(key: K, value: TaskDraft[K]) {
    draft = { ...draft, [key]: value };
    if (errors[key]) {
      const next = { ...errors };
      delete next[key];
      errors = next;
    }
  }

  function toggleWeekday(index: number) {
    const set = new Set<number>(draft.weekdays);
    if (set.has(index)) set.delete(index);
    else set.add(index);
    update('weekdays', [...set].sort((a, b) => a - b));
  }

  function changeKind(value: string) {
    update('scheduleKind', value as ScheduledTaskKind);
  }

  function payload(): ScheduledTaskInput {
    const base: ScheduledTaskInput = {
      title: draft.title.trim(),
      instructions: draft.instructions.trim(),
      schedule_kind: draft.scheduleKind,
      timezone: draft.timezone.trim(),
      model_connection_id: draft.modelConnectionId,
      model_id: draft.modelId,
      web_search: draft.webSearch,
      notification_mode: draft.notificationMode,
      end_date: draft.endDate.trim() || null
    };
    if (draft.scheduleKind === 'once') {
      base.in_minutes = draft.inMinutes;
    } else if (draft.scheduleKind === 'hourly') {
      base.time = draft.time.trim();
    } else {
      base.time = draft.time.trim();
      if (draft.scheduleKind === 'weekly') base.weekdays = draft.weekdays;
      if (draft.scheduleKind === 'monthly') base.day_of_month = draft.dayOfMonth;
    }
    if (task) base.conversation_id = task.conversation_id;
    return base;
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (busy) return;
    const validation = validateTaskDraft(draft);
    errors = validation;
    if (hasErrors(validation)) return;
    busy = true;
    serverError = '';
    try {
      const saved = await scheduledState.saveTask(payload(), task ? task.id : null);
      if (saved) {
        toasts.success(task ? 'Task updated.' : 'Task scheduled.');
        onSaved(saved);
      }
    } catch (cause) {
      // The form keeps every value; only the server message is shown.
      serverError = cause instanceof Error ? cause.message : 'The task could not be saved.';
    } finally {
      busy = false;
    }
  }
</script>

<Dialog.Root {open} onOpenChange={value => { if (!value) onClose(); }}>
  <Dialog.Overlay>
    {#snippet child({ props })}
      {@const overlayProps = withoutStyle(props)}
      <div {...overlayProps} class="dialog-overlay"></div>
    {/snippet}
  </Dialog.Overlay>
  <Dialog.Content preventScroll={false} preventOverflowTextSelection={false}>
    {#snippet child({ props })}
      {@const contentProps = withoutStyle(props)}
      <div {...contentProps} class="dialog-content task-editor">
        <div class="dialog-header">
          <Dialog.Title class="dialog-title" id={titleId}>{task ? 'Edit scheduled task' : 'New scheduled task'}</Dialog.Title>
        </div>
        <form class="dialog-body task-editor-body" onsubmit={save} novalidate>
          {#if serverError}
            <p class="task-editor-error" role="alert">{serverError}</p>
          {/if}
          <label class="field">
            <span>Task name</span>
            <input
              class="input"
              value={draft.title}
              maxlength="120"
              aria-invalid={errors.title ? 'true' : undefined}
              oninput={event => update('title', (event.currentTarget as HTMLInputElement).value)}
            />
            {#if errors.title}<span class="field-error">{errors.title}</span>{/if}
          </label>
          <label class="field">
            <span>Instructions</span>
            <textarea
              class="textarea"
              rows="6"
              maxlength="8000"
              aria-invalid={errors.instructions ? 'true' : undefined}
              value={draft.instructions}
              oninput={event => update('instructions', (event.currentTarget as HTMLTextAreaElement).value)}
            ></textarea>
            <span class="hint">{instructionsLength.toLocaleString()} of 8,000 characters. Scheduled runs use these instructions, not this chat's earlier messages or attachments.</span>
            {#if errors.instructions}<span class="field-error">{errors.instructions}</span>{/if}
          </label>

          <fieldset class="task-editor-group">
            <legend>Schedule</legend>
            <label class="field">
              <span>Repeat</span>
              <select class="select" value={draft.scheduleKind} onchange={event => changeKind((event.currentTarget as HTMLSelectElement).value)}>
                {#each SCHEDULE_KINDS as kind (kind.value)}
                  <option value={kind.value}>{kind.label}</option>
                {/each}
              </select>
            </label>
            {#if draft.scheduleKind === 'once'}
              <label class="field">
                <span>Run in minutes</span>
                <input
                  class="input"
                  type="number"
                  min="1"
                  max="10080"
                  value={draft.inMinutes ?? ''}
                  aria-invalid={errors.inMinutes ? 'true' : undefined}
                  oninput={event => update('inMinutes', Number((event.currentTarget as HTMLInputElement).value) || null)}
                />
                {#if errors.inMinutes}<span class="field-error">{errors.inMinutes}</span>{/if}
              </label>
            {:else if draft.scheduleKind === 'hourly'}
              <label class="field">
                <span>Minute of the hour</span>
                <input
                  class="input"
                  value={draft.time}
                  inputmode="numeric"
                  maxlength="2"
                  aria-invalid={errors.time ? 'true' : undefined}
                  oninput={event => update('time', (event.currentTarget as HTMLInputElement).value)}
                />
                {#if errors.time}<span class="field-error">{errors.time}</span>{/if}
              </label>
            {:else}
              <label class="field">
                <span>Time</span>
                <input
                  class="input"
                  type="time"
                  value={draft.time}
                  aria-invalid={errors.time ? 'true' : undefined}
                  oninput={event => update('time', (event.currentTarget as HTMLInputElement).value)}
                />
                {#if errors.time}<span class="field-error">{errors.time}</span>{/if}
              </label>
            {/if}
            {#if draft.scheduleKind === 'weekly'}
              <div class="field">
                <span id="weekday-label">Weekdays</span>
                <div class="weekday-row" role="group" aria-labelledby="weekday-label">
                  {#each WEEKDAY_LABELS as label, index (label)}
                    <button
                      type="button"
                      class="weekday-toggle"
                      class:is-selected={draft.weekdays.includes(index)}
                      aria-pressed={draft.weekdays.includes(index)}
                      onclick={() => toggleWeekday(index)}
                    >{label}</button>
                  {/each}
                </div>
                {#if errors.weekdays}<span class="field-error">{errors.weekdays}</span>{/if}
              </div>
            {/if}
            {#if draft.scheduleKind === 'monthly'}
              <label class="field">
                <span>Day of month</span>
                <input
                  class="input"
                  type="number"
                  min="1"
                  max="28"
                  value={draft.dayOfMonth ?? ''}
                  aria-invalid={errors.dayOfMonth ? 'true' : undefined}
                  oninput={event => update('dayOfMonth', Number((event.currentTarget as HTMLInputElement).value) || null)}
                />
                {#if errors.dayOfMonth}<span class="field-error">{errors.dayOfMonth}</span>{/if}
              </label>
            {/if}
            <label class="field">
              <span>Timezone</span>
              <select
                class="select"
                value={draft.timezone}
                aria-invalid={errors.timezone ? 'true' : undefined}
                onchange={event => update('timezone', (event.currentTarget as HTMLSelectElement).value)}
              >
                {#each timezoneOptions as zone (zone)}
                  <option value={zone}>{zone}</option>
                {/each}
              </select>
              {#if errors.timezone}<span class="field-error">{errors.timezone}</span>{/if}
            </label>
            <label class="field">
              <span>End date (optional)</span>
              <input
                class="input"
                type="date"
                value={draft.endDate}
                aria-invalid={errors.endDate ? 'true' : undefined}
                oninput={event => update('endDate', (event.currentTarget as HTMLInputElement).value)}
              />
              {#if errors.endDate}<span class="field-error">{errors.endDate}</span>{/if}
            </label>
          </fieldset>

          <fieldset class="task-editor-group">
            <legend>Model and capabilities</legend>
            <label class="field">
              <span>Connection</span>
              <select
                class="select"
                value={draft.modelConnectionId}
                aria-invalid={errors.modelConnectionId ? 'true' : undefined}
                onchange={event => {
                  const id = (event.currentTarget as HTMLSelectElement).value;
                  update('modelConnectionId', id);
                  update('modelId', '');
                  void app.loadModels(id).catch(() => undefined);
                }}
              >
                <option value="">Choose a connection</option>
                {#each connections as connection (connection.id)}
                  <option value={connection.id}>{connection.name}</option>
                {/each}
              </select>
              {#if errors.modelConnectionId}<span class="field-error">{errors.modelConnectionId}</span>{/if}
            </label>
            <label class="field">
              <span>Model</span>
              <select
                class="select"
                value={draft.modelId}
                aria-invalid={errors.modelId ? 'true' : undefined}
                onchange={event => update('modelId', (event.currentTarget as HTMLSelectElement).value)}
              >
                <option value="">Choose a model</option>
                {#each models as model (model.id)}
                  <option value={model.id}>{model.id}</option>
                {/each}
              </select>
              {#if errors.modelId}<span class="field-error">{errors.modelId}</span>{/if}
            </label>
            <label class="check-row">
              <input
                type="checkbox"
                checked={draft.webSearch}
                onchange={event => update('webSearch', (event.currentTarget as HTMLInputElement).checked)}
              />
              <span>Allow web search in task runs<span class="hint">Uses the regular search tools. Attachments, plugins, charts and deep research never apply.</span></span>
            </label>
            <label class="field">
              <span>Notifications</span>
              <select
                class="select"
                value={draft.notificationMode}
                onchange={event => update('notificationMode', (event.currentTarget as HTMLSelectElement).value as 'model_decides' | 'always')}
              >
                <option value="model_decides">Only when the task finds something worth reporting</option>
                <option value="always">Always send the final answer</option>
              </select>
            </label>
          </fieldset>

          <div class="dialog-footer task-editor-footer">
            <button type="button" class="btn btn--secondary" onclick={onClose} disabled={busy}>Cancel</button>
            <button type="submit" class="btn btn--primary" disabled={busy}>
              {busy ? 'Saving…' : task ? 'Save task' : 'Create task'}
            </button>
          </div>
        </form>
      </div>
    {/snippet}
  </Dialog.Content>
</Dialog.Root>

<style>
  .task-editor {
    max-width: 720px;
    width: min(720px, calc(100vw - 32px));
  }

  .task-editor-body {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    min-width: 0;
    gap: 14px;
    max-height: min(72vh, 720px);
    overflow-y: auto;
  }

  .task-editor-body > *,
  .task-editor-group > * {
    min-width: 0;
  }

  .task-editor-group {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    min-width: 0;
    border: 1px solid var(--border);
    border-radius: 12px;
    padding: 12px;
    display: grid;
    gap: 12px;
  }

  .task-editor-group legend {
    padding: 0 6px;
    font-size: var(--fs-md);
    font-weight: 650;
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .task-editor-error {
    margin: 0;
    padding: 10px 12px;
    border-radius: 10px;
    background: var(--danger-soft, #fdecec);
    color: var(--danger, #8a1c1c);
  }

  .weekday-row {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
  }

  .weekday-toggle {
    min-width: 46px;
    padding: 6px 8px;
    border-radius: 999px;
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--text-muted);
    font: inherit;
    cursor: pointer;
  }

  .weekday-toggle.is-selected {
    border-color: var(--accent);
    color: var(--text);
    background: var(--surface-raised);
    font-weight: 600;
  }

  .task-editor-footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
