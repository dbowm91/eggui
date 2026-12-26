import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('./api', async importOriginal => {
  const actual = await importOriginal<typeof import('./api')>();
  return {
    ...actual,
    notifications: vi.fn(),
    unreadNotificationCount: vi.fn(),
    markNotificationRead: vi.fn(),
    markAllNotificationsRead: vi.fn(),
    deleteNotification: vi.fn(),
    scheduledTasks: vi.fn(),
    scheduledTaskRuns: vi.fn(),
    patchScheduledTask: vi.fn(),
    runScheduledTaskNow: vi.fn(),
    cancelScheduledTaskRun: vi.fn(),
    deleteScheduledTask: vi.fn()
  };
});

import * as api from './api';
import { scheduledState } from './scheduled-state.svelte';
import { toasts } from './toasts.svelte';
import type { NotificationRecord, ScheduledTask, ScheduledTaskRun } from './api';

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
    created_at_ms: Date.now(),
    read_at_ms: null,
    task_title: 'Codex reset watch',
    ...overrides
  };
}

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

function run(overrides: Partial<ScheduledTaskRun> = {}): ScheduledTaskRun {
  return {
    id: 'run-1',
    task_id: 'task-1',
    scheduled_for_ms: 1,
    trigger: 'schedule',
    status: 'completed',
    conversation_id: 'conv-1',
    run_id: 'ordinary-run',
    started_at_ms: 1,
    finished_at_ms: 2,
    timezone: 'America/New_York',
    instructions_snapshot: 'Check.',
    findings: 'Nothing new.',
    error_code: null,
    error_message: null,
    missed_count: 0,
    created_at_ms: 1,
    ...overrides
  };
}

beforeEach(() => {
  vi.mocked(api.notifications).mockResolvedValue([]);
  vi.mocked(api.unreadNotificationCount).mockResolvedValue(0);
  vi.mocked(api.markNotificationRead).mockResolvedValue(undefined);
  vi.mocked(api.markAllNotificationsRead).mockResolvedValue(undefined);
  vi.mocked(api.deleteNotification).mockResolvedValue(undefined);
  vi.mocked(api.scheduledTasks).mockResolvedValue([]);
  vi.mocked(api.scheduledTaskRuns).mockResolvedValue([]);
  vi.mocked(api.patchScheduledTask).mockResolvedValue(task());
  vi.mocked(api.runScheduledTaskNow).mockResolvedValue(run());
  vi.mocked(api.cancelScheduledTaskRun).mockResolvedValue(undefined);
  vi.mocked(api.deleteScheduledTask).mockResolvedValue(undefined);
  scheduledState.actionBusy = '';
  scheduledState.notifications = [];
  scheduledState.unread = 0;
  scheduledState.tasks = [];
  scheduledState.runs = [];
  scheduledState.notificationPanelOpen = false;
  scheduledState.browserNotifications = false;
  window.location.hash = '';
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe('notification bell state', () => {
  it('loads the unread count and refetches on a workspace change', async () => {
    vi.mocked(api.notifications).mockResolvedValue([notification()]);
    vi.mocked(api.unreadNotificationCount).mockResolvedValue(1);
    await scheduledState.loadNotifications();
    expect(scheduledState.unread).toBe(1);
    expect(scheduledState.notifications).toHaveLength(1);
    scheduledState.onWorkspaceChanged('notifications');
    await vi.waitFor(() => expect(api.notifications).toHaveBeenCalledTimes(2));
  });

  it('marks one notification read and decrements the badge', async () => {
    scheduledState.notifications = [notification()];
    scheduledState.unread = 1;
    await scheduledState.markRead(scheduledState.notifications[0]);
    expect(api.markNotificationRead).toHaveBeenCalledWith('n1');
    expect(scheduledState.unread).toBe(0);
    expect(scheduledState.notifications[0].read_at_ms).not.toBeNull();
  });

  it('marks all read, deletes one, and opens the source conversation', async () => {
    scheduledState.notifications = [notification(), notification({ id: 'n2', seq: 2 })];
    scheduledState.unread = 2;
    await scheduledState.markAllRead();
    expect(api.markAllNotificationsRead).toHaveBeenCalled();
    expect(scheduledState.unread).toBe(0);
    await scheduledState.deleteNotification(scheduledState.notifications[1]);
    expect(api.deleteNotification).toHaveBeenCalledWith('n2');
    expect(scheduledState.notifications).toHaveLength(1);
    scheduledState.openNotification({
      ...scheduledState.notifications[0],
      read_at_ms: null,
      conversation_id: 'conv-9'
    });
    expect(window.location.hash).toBe('#/chat/conv-9');
    expect(scheduledState.notificationPanelOpen).toBe(false);
  });

  it('falls back to the task detail when the conversation is gone', () => {
    scheduledState.openNotification(notification({ conversation_id: null, read_at_ms: 1 }));
    expect(window.location.hash).toBe('#/scheduled/task-1');
  });
});

describe('browser notification permission', () => {
  it('reports unsupported when the browser has no Notification API', async () => {
    await scheduledState.requestPermission();
    expect(scheduledState.permission).toBe('unsupported');
  });

  it('records a granted permission and opts in', async () => {
    const requestPermission = vi.fn().mockResolvedValue('granted');
    vi.stubGlobal('Notification', Object.assign(function Notification() {}, {
      permission: 'default',
      requestPermission
    }));
    await scheduledState.requestPermission();
    expect(scheduledState.permission).toBe('granted');
    expect(scheduledState.browserNotifications).toBe(true);
    expect(requestPermission).toHaveBeenCalledTimes(1);
  });

  it('keeps opt-out state when the permission is denied', async () => {
    const requestPermission = vi.fn().mockResolvedValue('denied');
    vi.stubGlobal('Notification', Object.assign(function Notification() {}, {
      permission: 'default',
      requestPermission
    }));
    await scheduledState.requestPermission();
    expect(scheduledState.permission).toBe('denied');
    expect(scheduledState.browserNotifications).toBe(false);
  });
});

describe('task selection', () => {
  it('loads run history for the selected task', async () => {
    vi.mocked(api.scheduledTaskRuns).mockResolvedValue([run()]);
    await scheduledState.selectTask('task-1');
    expect(scheduledState.selectedTaskId).toBe('task-1');
    expect(scheduledState.runs).toHaveLength(1);
    await scheduledState.selectTask(null);
    expect(scheduledState.runs).toHaveLength(0);
  });

  it('loads the task that owns a conversation for the in-chat toast', async () => {
    vi.mocked(api.scheduledTasks).mockResolvedValue([task()]);
    await scheduledState.loadForConversation('conv-1');
    expect(api.scheduledTasks).toHaveBeenCalledWith('conv-1');
    expect(scheduledState.conversationTask?.id).toBe('task-1');
    await scheduledState.loadForConversation(null);
    expect(scheduledState.conversationTask).toBeNull();
  });

  it('raises one toast for a task that appears while its chat is open', async () => {
    toasts.clear();
    // A task that was already attached when the chat opened is not announced.
    vi.mocked(api.scheduledTasks).mockResolvedValue([task()]);
    await scheduledState.loadForConversation('conv-toast');
    expect(toasts.items).toHaveLength(0);
    // A task created while the chat is open raises a toast, never a banner.
    vi.mocked(api.scheduledTasks).mockResolvedValue([task({ id: 'task-2' })]);
    await scheduledState.loadForConversation('conv-toast');
    expect(toasts.items).toHaveLength(1);
    expect(toasts.items[0].message).toContain('Scheduled task');
    expect(toasts.items[0].message).toContain('next run');
    // The same task is not announced twice.
    await scheduledState.loadForConversation('conv-toast');
    expect(toasts.items).toHaveLength(1);
    toasts.clear();
  });
});

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(res => { resolve = res; });
  return { promise, resolve };
}

describe('stale async responses', () => {
  it('drops a slow task-list load when a newer load completes', async () => {
    const slow = deferred<ScheduledTask[]>();
    const fast = deferred<ScheduledTask[]>();
    vi.mocked(api.scheduledTasks).mockReturnValueOnce(slow.promise).mockReturnValueOnce(fast.promise);
    const first = scheduledState.load();
    const second = scheduledState.load();
    fast.resolve([task({ id: 'newer' })]);
    await second;
    slow.resolve([task({ id: 'older' })]);
    await first;
    expect(scheduledState.tasks.map(item => item.id)).toEqual(['newer']);
    expect(scheduledState.loading).toBe(false);
  });

  it('drops a slow conversation task load after switching conversations', async () => {
    const slow = deferred<ScheduledTask[]>();
    const fast = deferred<ScheduledTask[]>();
    vi.mocked(api.scheduledTasks).mockReturnValueOnce(slow.promise).mockReturnValueOnce(fast.promise);
    const first = scheduledState.loadForConversation('conv-a');
    const second = scheduledState.loadForConversation('conv-b');
    fast.resolve([task({ id: 'task-b', conversation_id: 'conv-b' })]);
    await second;
    slow.resolve([task({ id: 'task-a', conversation_id: 'conv-a' })]);
    await first;
    expect(scheduledState.conversationTask?.id).toBe('task-b');
  });

  it('drops a slow run-history response after selecting another task', async () => {
    const slow = deferred<ScheduledTaskRun[]>();
    const fast = deferred<ScheduledTaskRun[]>();
    vi.mocked(api.scheduledTaskRuns).mockReturnValueOnce(slow.promise).mockReturnValueOnce(fast.promise);
    const first = scheduledState.selectTask('task-a');
    const second = scheduledState.selectTask('task-b');
    fast.resolve([run({ id: 'run-b', task_id: 'task-b' })]);
    await second;
    slow.resolve([run({ id: 'run-a', task_id: 'task-a' })]);
    await first;
    expect(scheduledState.selectedTaskId).toBe('task-b');
    expect(scheduledState.runs.map(item => item.id)).toEqual(['run-b']);
    expect(scheduledState.runsLoading).toBe(false);
  });

  it('drops a slow refresh for a previous selection', async () => {
    const slow = deferred<ScheduledTaskRun[]>();
    const fast = deferred<ScheduledTaskRun[]>();
    vi.mocked(api.scheduledTaskRuns).mockReturnValueOnce(slow.promise).mockReturnValueOnce(fast.promise);
    scheduledState.selectedTaskId = 'task-a';
    const first = scheduledState.refreshRuns();
    scheduledState.selectedTaskId = 'task-b';
    const second = scheduledState.refreshRuns();
    fast.resolve([run({ id: 'run-b', task_id: 'task-b' })]);
    await second;
    slow.resolve([run({ id: 'run-a', task_id: 'task-a' })]);
    await first;
    expect(scheduledState.runs.map(item => item.id)).toEqual(['run-b']);
  });

  it('drops a slow notification load that finishes after a newer one', async () => {
    const slow = deferred<NotificationRecord[]>();
    const fast = deferred<NotificationRecord[]>();
    vi.mocked(api.notifications)
      .mockReturnValueOnce(slow.promise)
      .mockReturnValueOnce(fast.promise);
    vi.mocked(api.unreadNotificationCount)
      .mockResolvedValueOnce(1)
      .mockResolvedValueOnce(2);
    const first = scheduledState.loadNotifications();
    const second = scheduledState.loadNotifications();
    fast.resolve([notification({ id: 'n-new', seq: 9 })]);
    await second;
    slow.resolve([notification({ id: 'n-old', seq: 1 })]);
    await first;
    expect(scheduledState.notifications.map(item => item.id)).toEqual(['n-new']);
    expect(scheduledState.unread).toBe(2);
  });
});

describe('task action serialization', () => {
  it('blocks every other task action while one is in flight and clears busy only for the owner', async () => {
    const pending = deferred<ScheduledTask>();
    vi.mocked(api.patchScheduledTask).mockReturnValueOnce(pending.promise);
    const first = scheduledState.patchTask('task-a', { state: 'paused' });
    expect(scheduledState.actionBusy).toBe('task-a');

    await scheduledState.runNow('task-b');
    expect(api.runScheduledTaskNow).not.toHaveBeenCalled();
    await scheduledState.stopRun('task-b');
    expect(api.cancelScheduledTaskRun).not.toHaveBeenCalled();
    await scheduledState.remove('task-b');
    expect(api.deleteScheduledTask).not.toHaveBeenCalled();
    expect(await scheduledState.patchTask('task-b', { state: 'paused' })).toBe(false);
    expect(api.patchScheduledTask).toHaveBeenCalledTimes(1);
    expect(scheduledState.actionBusy).toBe('task-a');

    pending.resolve(task({ id: 'task-a', state: 'paused' }));
    expect(await first).toBe(true);
    expect(scheduledState.actionBusy).toBe('');
  });

  it('does not clear a newer action when an action from before reset settles', async () => {
    const slow = deferred<ScheduledTask>();
    vi.mocked(api.patchScheduledTask).mockReturnValueOnce(slow.promise);
    const old = scheduledState.patchTask('task-a', { state: 'paused' });
    scheduledState.reset();
    expect(scheduledState.actionBusy).toBe('');

    const newest = deferred<ScheduledTask>();
    vi.mocked(api.patchScheduledTask).mockReturnValueOnce(newest.promise);
    const current = scheduledState.patchTask('task-b', { state: 'paused' });
    expect(scheduledState.actionBusy).toBe('task-b');

    slow.resolve(task({ id: 'task-a', state: 'paused' }));
    await old;
    expect(scheduledState.actionBusy).toBe('task-b');

    newest.resolve(task({ id: 'task-b', state: 'paused' }));
    await current;
    expect(scheduledState.actionBusy).toBe('');
  });
});
