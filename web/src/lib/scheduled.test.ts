import { describe, expect, it } from 'vitest';
import {
  SCHEDULE_KINDS,
  draftFromTask,
  emptyDraft,
  filterTasks,
  formatDuration,
  formatMinutes,
  formatNextRun,
  formatRelativeTime,
  hasErrors,
  isHttpUrl,
  maskToWeekdays,
  notificationPreview,
  notificationSegments,
  pauseReasonLabel,
  runStatusLabel,
  stateLabel,
  triggerLabel,
  unreadCount,
  validateTaskDraft,
  weekdaysToMask
} from './scheduled';
import type { NotificationRecord, ScheduledTask } from './api';

function task(overrides: Partial<ScheduledTask> = {}): ScheduledTask {
  return {
    id: 'task-1',
    title: 'Codex reset watch',
    instructions: 'Check the status page.',
    conversation_id: 'conv-1',
    schedule_kind: 'hourly',
    timezone: 'America/New_York',
    minute_of_hour: 0,
    time_of_day_minutes: null,
    weekday_mask: null,
    day_of_month: null,
    once_at_ms: null,
    end_at_ms: null,
    next_run_at_ms: null,
    state: 'active',
    pause_reason: null,
    model_connection_id: 'conn',
    model_id: 'model',
    web_search: true,
    notification_mode: 'model_decides',
    consecutive_failures: 0,
    run_count: 0,
    last_run_at_ms: null,
    last_success_at_ms: null,
    created_at_ms: 0,
    updated_at_ms: 0,
    schedule_summary: 'Every hour at :00',
    ...overrides
  };
}

function notification(overrides: Partial<NotificationRecord> = {}): NotificationRecord {
  return {
    seq: 1,
    id: 'n1',
    kind: 'task',
    task_id: 'task-1',
    task_run_id: null,
    conversation_id: 'conv-1',
    run_id: null,
    title: 'New reset',
    body: 'A reset was announced.',
    source_url: null,
    dedupe_key: null,
    created_at_ms: 1_800_000_000_000,
    read_at_ms: null,
    task_title: 'Codex reset watch',
    ...overrides
  };
}

describe('schedule helpers', () => {
  it('formats and parses minutes and weekday masks', () => {
    expect(formatMinutes(0)).toBe('00:00');
    expect(formatMinutes(9 * 60 + 5)).toBe('09:05');
    expect(formatMinutes(2000)).toBe('23:59');
    expect(maskToWeekdays(0b0000101)).toEqual([0, 2]);
    expect(weekdaysToMask([0, 2])).toBe(0b0000101);
    expect(weekdaysToMask([])).toBe(0);
    expect(SCHEDULE_KINDS.map(kind => kind.value)).toEqual([
      'once',
      'hourly',
      'daily',
      'weekdays',
      'weekly',
      'monthly'
    ]);
  });

  it('renders the next run in the task timezone', () => {
    const now = Date.parse('2026-11-09T15:00:00Z'); // 10:00 in New York
    const today = Date.parse('2026-11-09T19:30:00Z'); // 14:30 in New York
    const tomorrow = Date.parse('2026-11-10T14:00:00Z');
    expect(formatNextRun(today, 'America/New_York', now)).toBe('Today 14:30');
    expect(formatNextRun(tomorrow, 'America/New_York', now)).toBe('Tomorrow 09:00');
    expect(formatNextRun(null, 'America/New_York', now)).toBe('No next run');
  });

  it('formats relative times and durations without inventing values', () => {
    const now = 1_800_000_000_000;
    expect(formatRelativeTime(now - 30_000, now)).toBe('Just now');
    expect(formatRelativeTime(now - 5 * 60_000, now)).toBe('5m ago');
    expect(formatRelativeTime(now - 3 * 3_600_000, now)).toBe('3h ago');
    expect(formatRelativeTime(now - 2 * 86_400_000, now)).toBe('2d ago');
    expect(formatDuration(0, 65_000)).toBe('1m 5s');
    expect(formatDuration(0, null)).toBe('In progress');
  });
});

describe('task editor validation', () => {
  it('accepts a well-formed recurring draft', () => {
    const draft = { ...emptyDraft('America/New_York'), title: 'Watch', instructions: 'Watch it.', modelConnectionId: 'conn', modelId: 'model' };
    expect(hasErrors(validateTaskDraft(draft))).toBe(false);
  });

  it('rejects empty and oversized fields', () => {
    const draft = { ...emptyDraft('America/New_York'), modelConnectionId: 'c', modelId: 'm' };
    const errors = validateTaskDraft(draft);
    expect(errors.title).toBeTruthy();
    expect(errors.instructions).toBeTruthy();
    expect(validateTaskDraft({ ...draft, title: 'x'.repeat(121) }).title).toBeTruthy();
    expect(validateTaskDraft({ ...draft, instructions: 'x'.repeat(8001) }).instructions).toBeTruthy();
  });

  it('validates each schedule kind', () => {
    const base = { ...emptyDraft('UTC'), title: 'T', instructions: 'I', modelConnectionId: 'c', modelId: 'm' };
    expect(validateTaskDraft({ ...base, scheduleKind: 'hourly', time: '60' }).time).toBeTruthy();
    expect(validateTaskDraft({ ...base, scheduleKind: 'hourly', time: '05' }).time).toBeUndefined();
    expect(validateTaskDraft({ ...base, scheduleKind: 'daily', time: '25:00' }).time).toBeTruthy();
    expect(validateTaskDraft({ ...base, scheduleKind: 'weekdays', time: '09:00' }).time).toBeUndefined();
    expect(validateTaskDraft({ ...base, scheduleKind: 'weekly', weekdays: [] }).weekdays).toBeTruthy();
    expect(validateTaskDraft({ ...base, scheduleKind: 'weekly', weekdays: [0, 2] }).weekdays).toBeUndefined();
    expect(validateTaskDraft({ ...base, scheduleKind: 'monthly', dayOfMonth: 29 }).dayOfMonth).toBeTruthy();
    expect(validateTaskDraft({ ...base, scheduleKind: 'monthly', dayOfMonth: 28 }).dayOfMonth).toBeUndefined();
    expect(validateTaskDraft({ ...base, scheduleKind: 'once', inMinutes: 0 }).inMinutes).toBeTruthy();
    expect(validateTaskDraft({ ...base, scheduleKind: 'once', inMinutes: 10_081 }).inMinutes).toBeTruthy();
    expect(validateTaskDraft({ ...base, scheduleKind: 'once', inMinutes: 60 }).inMinutes).toBeUndefined();
    expect(validateTaskDraft({ ...base, endDate: '2026-13-01' }).endDate).toBeTruthy();
    expect(validateTaskDraft({ ...base, timezone: '' }).timezone).toBeTruthy();
  });

  it('round-trips a server task into a draft', () => {
    const draft = draftFromTask(
      task({ schedule_kind: 'weekly', weekday_mask: 0b0000101, time_of_day_minutes: 9 * 60 })
    );
    expect(draft.scheduleKind).toBe('weekly');
    expect(draft.weekdays).toEqual([0, 2]);
    expect(draft.time).toBe('09:00');
  });

  it('derives a one-time draft from the remaining time, with bounded fallbacks', () => {
    const now = Date.parse('2026-12-01T12:00:00Z');
    const once = (onceAtMs: number | null) =>
      draftFromTask(task({ schedule_kind: 'once', once_at_ms: onceAtMs }), now);
    expect(once(now + 90 * 60_000).inMinutes).toBe(90);
    expect(once(now + 20 * 86_400_000).inMinutes).toBe(10080);
    expect(once(now + 30_000).inMinutes).toBe(1);
    expect(once(now - 60_000).inMinutes).toBe(60);
    expect(once(null).inMinutes).toBe(60);
    expect(draftFromTask(task({ schedule_kind: 'hourly' }), now).inMinutes).toBeNull();
  });
});

describe('notification safety', () => {
  it('links only HTTP(S) URLs and keeps everything else as text', () => {
    const segments = notificationSegments(
      'See https://example.com/status and javascript:alert(1) plus <b>markup</b>'
    );
    expect(segments.filter(segment => segment.kind === 'link').map(segment => segment.value)).toEqual([
      'https://example.com/status'
    ]);
    const text = segments.filter(segment => segment.kind === 'text').map(segment => segment.value).join('');
    expect(text).toContain('javascript:alert(1)');
    expect(text).toContain('<b>markup</b>');
    expect(isHttpUrl('http://127.0.0.1:4173/x')).toBe(true);
    expect(isHttpUrl('data:text/html,hi')).toBe(false);
    expect(isHttpUrl('javascript:alert(1)')).toBe(false);
    expect(isHttpUrl(null)).toBe(false);
  });

  it('truncates previews without interpreting the body', () => {
    const preview = notificationPreview(notification({ body: '<img src=x onerror=alert(1)>' + 'x'.repeat(300) }), 40);
    expect(preview.startsWith('<img src=x onerror=alert(1)>')).toBe(true);
    expect([...preview].length).toBeLessThanOrEqual(40);
    expect(preview.endsWith('…')).toBe(true);
  });

  it('counts unread records and labels states', () => {
    expect(unreadCount([notification(), notification({ id: 'n2', read_at_ms: 5 })])).toBe(1);
    expect(stateLabel('needs_attention')).toBe('Needs attention');
    expect(pauseReasonLabel('failures')).toContain('five failed');
    expect(pauseReasonLabel('conversation_deleted')).toContain('deleted');
    expect(pauseReasonLabel(null)).toBe('');
    expect(runStatusLabel('skipped')).toBe('Skipped');
    expect(triggerLabel('catch_up')).toBe('Catch-up');
  });

  it('filters tasks into the five displayed state sets', () => {
    const tasks = [
      task({ id: 'active', state: 'active' }),
      task({ id: 'paused', state: 'paused' }),
      task({ id: 'needs-attention', state: 'needs_attention' }),
      task({ id: 'completed', state: 'completed' })
    ];
    expect(filterTasks(tasks, 'all').map(item => item.id)).toEqual([
      'active', 'paused', 'needs-attention', 'completed'
    ]);
    expect(filterTasks(tasks, 'active').map(item => item.id)).toEqual(['active']);
    expect(filterTasks(tasks, 'paused').map(item => item.id)).toEqual(['paused']);
    expect(filterTasks(tasks, 'needs_attention').map(item => item.id)).toEqual(['needs-attention']);
    expect(filterTasks(tasks, 'completed').map(item => item.id)).toEqual(['completed']);
  });
});
