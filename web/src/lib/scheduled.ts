// Pure helpers for the Scheduled page, editor validation and notifications.
// Kept free of Svelte so they are unit-testable without a component runtime.

import type {
  NotificationRecord,
  ScheduledTask,
  ScheduledTaskKind,
  ScheduledTaskNotificationMode,
  ScheduledTaskRun,
  ScheduledTaskState
} from './api';

export const SCHEDULE_KINDS: Array<{ value: ScheduledTaskKind; label: string }> = [
  { value: 'once', label: 'Once' },
  { value: 'hourly', label: 'Hourly' },
  { value: 'daily', label: 'Daily' },
  { value: 'weekdays', label: 'Weekdays' },
  { value: 'weekly', label: 'Weekly' },
  { value: 'monthly', label: 'Monthly' }
];

export const WEEKDAY_LABELS = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];

export type TaskDraft = {
  title: string;
  instructions: string;
  scheduleKind: ScheduledTaskKind;
  time: string;
  weekdays: number[];
  dayOfMonth: number | null;
  inMinutes: number | null;
  timezone: string;
  startDate: string;
  endDate: string;
  modelConnectionId: string;
  modelId: string;
  webSearch: boolean;
  notificationMode: ScheduledTaskNotificationMode;
};

export type TaskDraftErrors = Partial<Record<keyof TaskDraft, string>>;

export function emptyDraft(timezone: string): TaskDraft {
  return {
    title: '',
    instructions: '',
    scheduleKind: 'daily',
    time: '09:00',
    weekdays: [0],
    dayOfMonth: 1,
    inMinutes: 60,
    timezone,
    startDate: '',
    endDate: '',
    modelConnectionId: '',
    modelId: '',
    webSearch: true,
    notificationMode: 'model_decides'
  };
}

/** Minutes from now to the one-time run, bounded to the form's range. */
export function onceMinutesFromNow(onceAtMs: number | null | undefined, nowMs = Date.now()): number {
  if (onceAtMs === null || onceAtMs === undefined || !Number.isFinite(onceAtMs) || onceAtMs <= nowMs) {
    // A past or missing run time has nothing to count down; 60 is the sensible
    // default the form always used, ready for the owner to edit.
    return 60;
  }
  const minutes = Math.ceil((onceAtMs - nowMs) / 60_000);
  if (!Number.isFinite(minutes)) return 60;
  return Math.max(1, Math.min(10080, minutes));
}

export function draftFromTask(task: ScheduledTask, nowMs = Date.now()): TaskDraft {
  return {
    title: task.title,
    instructions: task.instructions,
    scheduleKind: task.schedule_kind,
    time: formatMinutes(task.time_of_day_minutes ?? task.minute_of_hour ?? 0),
    weekdays: maskToWeekdays(task.weekday_mask ?? 0),
    dayOfMonth: task.day_of_month ?? 1,
    inMinutes: task.schedule_kind === 'once' ? onceMinutesFromNow(task.once_at_ms, nowMs) : null,
    timezone: task.timezone,
    startDate: '',
    endDate: task.end_at_ms ? isoDateInZone(task.end_at_ms, task.timezone) : '',
    modelConnectionId: task.model_connection_id,
    modelId: task.model_id,
    webSearch: task.web_search,
    notificationMode: task.notification_mode
  };
}

/** Mirrors the server's schedule validation so the form can fail fast. */
export function validateTaskDraft(draft: TaskDraft): TaskDraftErrors {
  const errors: TaskDraftErrors = {};
  const title = draft.title.trim();
  if (title.length === 0) errors.title = 'Give the task a name.';
  else if ([...title].length > 120) errors.title = 'Use at most 120 characters.';
  const instructions = draft.instructions.trim();
  if (instructions.length === 0) errors.instructions = 'Describe what the task should do.';
  else if ([...instructions].length > 8000) errors.instructions = 'Use at most 8,000 characters.';
  if (!draft.timezone.trim()) errors.timezone = 'Choose a timezone.';
  if (!draft.modelConnectionId) errors.modelConnectionId = 'Choose a provider connection.';
  if (!draft.modelId.trim()) errors.modelId = 'Choose a model.';
  switch (draft.scheduleKind) {
    case 'once':
      if (draft.inMinutes === null || !Number.isFinite(draft.inMinutes)) {
        errors.inMinutes = 'Choose when the task should run.';
      } else if (!Number.isInteger(draft.inMinutes) || draft.inMinutes < 1 || draft.inMinutes > 10080) {
        errors.inMinutes = 'Use 1 to 10,080 minutes.';
      }
      break;
    case 'hourly':
      if (!/^\d{1,2}$/.test(draft.time.trim()) || Number(draft.time) > 59) {
        errors.time = 'Use a minute between 0 and 59.';
      }
      break;
    case 'weekly':
      if (!validTime(draft.time)) errors.time = 'Use a time such as 09:00.';
      if (draft.weekdays.length === 0) errors.weekdays = 'Choose at least one weekday.';
      break;
    case 'monthly':
      if (!validTime(draft.time)) errors.time = 'Use a time such as 09:00.';
      if (draft.dayOfMonth === null || draft.dayOfMonth < 1 || draft.dayOfMonth > 28) {
        errors.dayOfMonth = 'Use a day between 1 and 28.';
      }
      break;
    default:
      if (!validTime(draft.time)) errors.time = 'Use a time such as 09:00.';
      break;
  }
  if (draft.endDate.trim() && !validIsoDate(draft.endDate.trim())) {
    errors.endDate = 'Use a real date in YYYY-MM-DD form.';
  }
  return errors;
}

export function hasErrors(errors: TaskDraftErrors): boolean {
  return Object.keys(errors).length > 0;
}

function validIsoDate(value: string): boolean {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(value)) return false;
  const [year, month, day] = value.split('-').map(Number);
  const parsed = new Date(Date.UTC(year, month - 1, day));
  return (
    parsed.getUTCFullYear() === year &&
    parsed.getUTCMonth() === month - 1 &&
    parsed.getUTCDate() === day
  );
}

function validTime(value: string): boolean {
  return /^([01]?\d|2[0-3]):[0-5]\d$/.test(value.trim());
}

export function formatMinutes(minutes: number): string {
  const bounded = Math.max(0, Math.min(1439, Math.trunc(minutes)));
  return `${String(Math.floor(bounded / 60)).padStart(2, '0')}:${String(bounded % 60).padStart(2, '0')}`;
}

export function maskToWeekdays(mask: number): number[] {
  return [0, 1, 2, 3, 4, 5, 6].filter(index => (mask & (1 << index)) !== 0);
}

export function weekdaysToMask(values: number[]): number {
  return values.reduce((mask, value) => (value >= 0 && value <= 6 ? mask | (1 << value) : mask), 0);
}

export function scheduleKindLabel(kind: ScheduledTaskKind): string {
  return SCHEDULE_KINDS.find(entry => entry.value === kind)?.label ?? kind;
}

export function stateLabel(state: ScheduledTaskState): string {
  switch (state) {
    case 'active':
      return 'Active';
    case 'paused':
      return 'Paused';
    case 'needs_attention':
      return 'Needs attention';
    case 'completed':
      return 'Completed';
    default:
      return state;
  }
}

export function triggerLabel(trigger: ScheduledTaskRun['trigger']): string {
  switch (trigger) {
    case 'manual':
      return 'Run now';
    case 'catch_up':
      return 'Catch-up';
    default:
      return 'Schedule';
  }
}

export function runStatusLabel(status: ScheduledTaskRun['status']): string {
  switch (status) {
    case 'running':
      return 'Running';
    case 'completed':
      return 'Completed';
    case 'failed':
      return 'Failed';
    case 'cancelled':
      return 'Cancelled';
    case 'interrupted':
      return 'Interrupted';
    case 'skipped':
      return 'Skipped';
    default:
      return status;
  }
}

/** A local `YYYY-MM-DD` in the task timezone, used to seed the end-date input. */
export function isoDateInZone(instantMs: number, timezone: string): string {
  try {
    const parts = new Intl.DateTimeFormat('en-CA', {
      timeZone: timezone,
      year: 'numeric',
      month: '2-digit',
      day: '2-digit'
    }).formatToParts(new Date(instantMs));
    const get = (type: string) => parts.find(part => part.type === type)?.value ?? '';
    return `${get('year')}-${get('month')}-${get('day')}`;
  } catch {
    return '';
  }
}

/** "Today 14:00", "Tomorrow 09:00", "Mon 09:00" or a full date, in the task zone. */
export function formatNextRun(instantMs: number | null, timezone: string, nowMs = Date.now()): string {
  if (instantMs === null) return 'No next run';
  try {
    const formatted = new Intl.DateTimeFormat('en-US', {
      timeZone: timezone,
      weekday: 'short',
      month: 'short',
      day: 'numeric',
      hour: '2-digit',
      minute: '2-digit',
      hour12: false
    }).format(new Date(instantMs));
    const dateKey = (value: number) =>
      new Intl.DateTimeFormat('en-CA', {
        timeZone: timezone,
        year: 'numeric',
        month: '2-digit',
        day: '2-digit'
      }).format(new Date(value));
    const time = new Intl.DateTimeFormat('en-US', {
      timeZone: timezone,
      hour: '2-digit',
      minute: '2-digit',
      hour12: false
    }).format(new Date(instantMs));
    const days = Math.round(
      (Date.parse(`${dateKey(instantMs)}T00:00:00Z`) - Date.parse(`${dateKey(nowMs)}T00:00:00Z`)) /
        86_400_000
    );
    if (days === 0) return `Today ${time}`;
    if (days === 1) return `Tomorrow ${time}`;
    if (days < 7) {
      const weekday = new Intl.DateTimeFormat('en-US', { timeZone: timezone, weekday: 'long' }).format(
        new Date(instantMs)
      );
      return `${weekday} ${time}`;
    }
    return formatted.replace(',', '');
  } catch {
    return new Date(instantMs).toLocaleString();
  }
}

export function formatRelativeTime(instantMs: number, nowMs = Date.now()): string {
  const delta = Math.max(0, nowMs - instantMs);
  const minutes = Math.floor(delta / 60_000);
  if (minutes < 1) return 'Just now';
  if (minutes < 60) return `${minutes}m ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours}h ago`;
  const days = Math.floor(hours / 24);
  if (days < 30) return `${days}d ago`;
  return new Date(instantMs).toLocaleDateString();
}

export function formatDuration(startedMs: number, finishedMs: number | null): string {
  if (finishedMs === null) return 'In progress';
  const seconds = Math.max(0, Math.round((finishedMs - startedMs) / 1000));
  if (seconds < 60) return `${seconds}s`;
  const minutes = Math.floor(seconds / 60);
  return `${minutes}m ${seconds % 60}s`;
}

/** Only absolute HTTP(S) links are ever rendered as links. */
export function isHttpUrl(value: string | null | undefined): value is string {
  if (!value) return false;
  try {
    const parsed = new URL(value);
    return parsed.protocol === 'http:' || parsed.protocol === 'https:';
  } catch {
    return false;
  }
}

export type NotificationSegment = { kind: 'text' | 'link'; value: string };

/**
 * Splits a notification body into plain-text and HTTP(S) link segments. The
 * text is never interpreted as HTML; anything that is not an http(s) URL stays
 * literal text.
 */
export function notificationSegments(body: string): NotificationSegment[] {
  const segments: NotificationSegment[] = [];
  const pattern = /https?:\/\/[^\s<>"']+/gi;
  let cursor = 0;
  for (const match of body.matchAll(pattern)) {
    const index = match.index ?? 0;
    const candidate = match[0];
    if (!isHttpUrl(candidate)) continue;
    if (index > cursor) segments.push({ kind: 'text', value: body.slice(cursor, index) });
    segments.push({ kind: 'link', value: candidate });
    cursor = index + candidate.length;
  }
  if (cursor < body.length) segments.push({ kind: 'text', value: body.slice(cursor) });
  return segments;
}

export function notificationPreview(record: NotificationRecord, limit = 120): string {
  const body = record.body.replace(/\s+/g, ' ').trim();
  return [...body].length > limit ? `${[...body].slice(0, limit - 1).join('')}…` : body;
}

export function unreadCount(records: NotificationRecord[]): number {
  return records.filter(record => record.read_at_ms === null).length;
}

/** Human reason for a paused task, never invented for a state we do not know. */
export function pauseReasonLabel(reason: string | null): string {
  switch (reason) {
    case 'owner':
      return 'Paused by you';
    case 'failures':
      return 'Paused after five failed runs';
    case 'conversation_deleted':
      return 'Paused because its chat was deleted';
    case 'conversation_archived':
      return 'Paused because its chat was archived';
    case 'inactive':
      return 'Paused after 90 days without a successful run';
    case null:
      return '';
    default:
      return 'Paused';
  }
}

export function filterTasks(
  tasks: ScheduledTask[],
  filter: 'all' | 'active' | 'paused' | 'needs_attention' | 'completed'
): ScheduledTask[] {
  if (filter === 'all') return tasks;
  return tasks.filter(task => task.state === filter);
}
