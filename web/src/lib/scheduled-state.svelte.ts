// Scheduled tasks and notifications state for the Scheduled page, the in-chat
// banner and the notification bell.

import {
  cancelScheduledTaskRun as cancelRunApi,
  createScheduledTask,
  deleteNotification as deleteNotificationApi,
  deleteScheduledTask,
  markAllNotificationsRead as markAllReadApi,
  markNotificationRead as markReadApi,
  notifications as fetchNotifications,
  patchScheduledTask,
  runScheduledTaskNow,
  scheduledTaskRuns,
  scheduledTasks,
  unreadNotificationCount,
  type NotificationRecord,
  type ScheduledTask,
  type ScheduledTaskInput,
  type ScheduledTaskPatch,
  type ScheduledTaskRun
} from './api';
import { toasts } from './toasts.svelte';
import { formatNextRun } from './scheduled';

const BROWSER_NOTIFICATIONS_KEY = 'eggui.browserNotifications';

function messageOf(cause: unknown, fallback: string): string {
  return cause instanceof Error && cause.message ? cause.message : fallback;
}

function storageGet(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function storageSet(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    /* Private mode: preference is session-only. */
  }
}

function browserNotificationsSupported(): boolean {
  return typeof window !== 'undefined' && typeof Notification !== 'undefined';
}

class ScheduledState {
  tasks = $state<ScheduledTask[]>([]);
  runs = $state<ScheduledTaskRun[]>([]);
  notifications = $state<NotificationRecord[]>([]);
  unread = $state(0);
  loading = $state(false);
  runsLoading = $state(false);
  saving = $state(false);
  error = $state('');
  actionBusy = $state('');
  selectedTaskId = $state<string | null>(null);
  conversationTask = $state<ScheduledTask | null>(null);
  notificationPanelOpen = $state(false);
  /** Which bell is open, so only one popover exists in the DOM. */
  notificationPanelPlacement = $state<'topbar' | 'sidebar'>('sidebar');
  browserNotifications = $state(storageGet(BROWSER_NOTIFICATIONS_KEY) === '1');
  permission = $state<NotificationPermission | 'unsupported'>(
    browserNotificationsSupported() ? Notification.permission : 'unsupported'
  );
  private lastSeenSeq = 0;
  private seeded = false;
  /** The chat currently open, so a task created by a model refreshes its toast. */
  private lastConversationId: string | null = null;
  /**
   * Task ids already seen per conversation. A task that was already attached
   * when the chat opened is not announced; only one that appears while the
   * chat is open raises a toast, so the banner never becomes a toast spam.
   */
  private seenTaskIds = new Map<string, Set<string>>();
  private tasksRequestToken = 0;
  private conversationRequestToken = 0;
  private selectTaskToken = 0;
  private refreshRunsToken = 0;
  private notificationsRequestToken = 0;
  private actionToken = 0;

  get selectedTask(): ScheduledTask | null {
    return this.tasks.find(task => task.id === this.selectedTaskId) ?? null;
  }

  get activeCount(): number {
    return this.tasks.filter(task => task.state === 'active').length;
  }

  get needsAttentionCount(): number {
    return this.tasks.filter(task => task.state === 'needs_attention').length;
  }

  async load(): Promise<void> {
    const token = ++this.tasksRequestToken;
    this.loading = true;
    this.error = '';
    try {
      const tasks = await scheduledTasks();
      if (token !== this.tasksRequestToken) return;
      this.tasks = tasks;
      if (this.selectedTaskId && !this.tasks.some(task => task.id === this.selectedTaskId)) {
        this.selectedTaskId = null;
        this.runs = [];
      }
    } catch (cause) {
      if (token === this.tasksRequestToken) {
        this.error = cause instanceof Error ? cause.message : 'Scheduled tasks could not be loaded.';
      }
    } finally {
      if (token === this.tasksRequestToken) this.loading = false;
    }
  }

  async loadForConversation(conversationId: string | null): Promise<void> {
    this.lastConversationId = conversationId;
    const token = ++this.conversationRequestToken;
    if (!conversationId) {
      this.conversationTask = null;
      return;
    }
    try {
      const tasks = await scheduledTasks(conversationId);
      if (token !== this.conversationRequestToken || this.lastConversationId !== conversationId) return;
      this.conversationTask = tasks[0] ?? null;
      this.announceNewTasks(conversationId, tasks);
    } catch {
      if (token === this.conversationRequestToken && this.lastConversationId === conversationId) {
        this.conversationTask = null;
      }
    }
  }

  /**
   * A scheduled task never owns a banner in the chat. It raises one toast
   * instead, when it appears while its conversation is open.
   */
  private announceNewTasks(conversationId: string, tasks: ScheduledTask[]): void {
    const seen = this.seenTaskIds.get(conversationId);
    if (!seen) {
      this.seenTaskIds.set(conversationId, new Set(tasks.map(task => task.id)));
      return;
    }
    for (const task of tasks) {
      if (seen.has(task.id)) continue;
      seen.add(task.id);
      const next = formatNextRun(task.next_run_at_ms, task.timezone);
      toasts.info(`Scheduled task · ${task.title} · next run ${next}`);
    }
  }

  async selectTask(taskId: string | null): Promise<void> {
    this.selectedTaskId = taskId;
    this.runs = [];
    this.runsLoading = false;
    const token = ++this.selectTaskToken;
    const refreshToken = ++this.refreshRunsToken;
    if (!taskId) return;
    this.runsLoading = true;
    try {
      const runs = await scheduledTaskRuns(taskId);
      if (token !== this.selectTaskToken || this.selectedTaskId !== taskId || this.refreshRunsToken !== refreshToken) return;
      this.runs = runs;
    } catch (cause) {
      if (token !== this.selectTaskToken || this.selectedTaskId !== taskId || this.refreshRunsToken !== refreshToken) return;
      toasts.error(messageOf(cause, 'Run history could not be loaded.'));
    } finally {
      if (token === this.selectTaskToken) this.runsLoading = false;
    }
  }

  async refreshRuns(): Promise<void> {
    const taskId = this.selectedTaskId;
    if (!taskId) return;
    const token = ++this.refreshRunsToken;
    try {
      const runs = await scheduledTaskRuns(taskId);
      if (token === this.refreshRunsToken && this.selectedTaskId === taskId) this.runs = runs;
    } catch {
      /* The durable list is retried on the next change signal. */
    }
  }

  async loadNotifications(): Promise<void> {
    const token = ++this.notificationsRequestToken;
    try {
      const [records, unread] = await Promise.all([fetchNotifications(20), unreadNotificationCount()]);
      if (token !== this.notificationsRequestToken) return;
      const newest = records.reduce((max, record) => Math.max(max, record.seq), 0);
      if (this.seeded && newest > this.lastSeenSeq) {
        const fresh = records.filter(record => record.seq > this.lastSeenSeq);
        this.maybeShowBrowserNotification(fresh);
        // A new task notification refreshes the page when it is open.
        if (fresh.some(record => record.kind === 'task' || record.kind === 'failure')) {
          void this.load();
          void this.refreshRuns();
        }
      }
      this.notifications = records;
      this.unread = unread;
      this.lastSeenSeq = Math.max(this.lastSeenSeq, newest);
      this.seeded = true;
    } catch {
      /* The bell keeps its last state; the SSE reconnect retries. */
    }
  }

  /** Drop workspace state on sign-out; in-flight responses are ignored. */
  reset(): void {
    this.tasksRequestToken += 1;
    this.conversationRequestToken += 1;
    this.selectTaskToken += 1;
    this.refreshRunsToken += 1;
    this.notificationsRequestToken += 1;
    this.actionToken += 1;
    this.tasks = [];
    this.runs = [];
    this.notifications = [];
    this.unread = 0;
    this.loading = false;
    this.runsLoading = false;
    this.saving = false;
    this.error = '';
    this.actionBusy = '';
    this.selectedTaskId = null;
    this.conversationTask = null;
    this.notificationPanelOpen = false;
    this.lastSeenSeq = 0;
    this.seeded = false;
    this.lastConversationId = null;
    this.seenTaskIds.clear();
  }

  onWorkspaceChanged(scope: string): void {
    void this.loadNotifications();
    if (scope === 'tasks') {
      void this.load();
      void this.refreshRuns();
      if (this.lastConversationId) void this.loadForConversation(this.lastConversationId);
    }
  }

  private maybeShowBrowserNotification(fresh: NotificationRecord[]): void {
    if (
      fresh.length === 0 ||
      !this.browserNotifications ||
      !browserNotificationsSupported() ||
      Notification.permission !== 'granted' ||
      typeof document === 'undefined' ||
      !document.hidden
    ) {
      return;
    }
    const newest = fresh[0];
    try {
      const notification = new Notification(newest.title, {
        body: newest.body,
        tag: newest.id,
        data: { id: newest.id, taskId: newest.task_id, conversationId: newest.conversation_id }
      });
      notification.onclick = () => {
        window.focus();
        this.openNotification(newest);
        notification.close();
      };
    } catch {
      /* The in-app bell remains the baseline surface. */
    }
  }

  async setBrowserNotifications(enabled: boolean): Promise<void> {
    if (enabled) {
      this.browserNotifications = true;
      storageSet(BROWSER_NOTIFICATIONS_KEY, '1');
      return;
    }
    this.browserNotifications = false;
    storageSet(BROWSER_NOTIFICATIONS_KEY, '0');
  }

  async requestPermission(): Promise<void> {
    if (!browserNotificationsSupported()) {
      this.permission = 'unsupported';
      return;
    }
    // Must be called from the click handler: browsers reject a deferred prompt.
    try {
      this.permission = await Notification.requestPermission();
    } catch {
      this.permission = Notification.permission;
    }
    if (this.permission === 'granted') {
      await this.setBrowserNotifications(true);
    }
  }

  refreshPermission(): void {
    this.permission = browserNotificationsSupported() ? Notification.permission : 'unsupported';
  }

  showTestNotification(): void {
    if (!browserNotificationsSupported() || Notification.permission !== 'granted') return;
    try {
      new Notification('EggUI notifications are on', {
        body: 'A scheduled task will show its result here while this page is open.',
        tag: 'eggui-test'
      });
    } catch {
      toasts.error('The browser refused the test notification.');
    }
  }

  async saveTask(draft: ScheduledTaskInput, taskId: string | null): Promise<ScheduledTask | null> {
    this.saving = true;
    try {
      const saved = taskId
        ? await patchScheduledTask(taskId, draft as ScheduledTaskPatch)
        : await createScheduledTask(draft);
      await this.load();
      await this.loadForConversation(saved.conversation_id);
      return saved;
    } catch (cause) {
      // No optimistic state survives a failed save: the caller keeps the form.
      throw cause;
    } finally {
      this.saving = false;
    }
  }

  async patchTask(taskId: string, patch: ScheduledTaskPatch): Promise<boolean> {
    if (this.actionBusy) return false;
    this.actionBusy = taskId;
    const token = ++this.actionToken;
    try {
      const saved = await patchScheduledTask(taskId, patch);
      await this.load();
      await this.loadForConversation(saved.conversation_id);
      if (this.selectedTaskId === taskId) await this.refreshRuns();
      return true;
    } catch (cause) {
      toasts.error(messageOf(cause, 'The task could not be updated.'));
      return false;
    } finally {
      if (this.actionToken === token) this.actionBusy = '';
    }
  }

  async pause(taskId: string): Promise<void> {
    await this.patchTask(taskId, { state: 'paused' });
  }

  async resume(taskId: string): Promise<void> {
    await this.patchTask(taskId, { state: 'active' });
  }

  async runNow(taskId: string): Promise<void> {
    if (this.actionBusy) return;
    this.actionBusy = taskId;
    const token = ++this.actionToken;
    try {
      await runScheduledTaskNow(taskId);
      await this.refreshRuns();
      await this.load();
    } catch (cause) {
      toasts.error(messageOf(cause, 'The task could not be started.'));
    } finally {
      if (this.actionToken === token) this.actionBusy = '';
    }
  }

  async stopRun(taskId: string): Promise<void> {
    if (this.actionBusy) return;
    this.actionBusy = taskId;
    const token = ++this.actionToken;
    try {
      await cancelRunApi(taskId);
      await this.refreshRuns();
    } catch (cause) {
      toasts.error(messageOf(cause, 'The run could not be stopped.'));
    } finally {
      if (this.actionToken === token) this.actionBusy = '';
    }
  }

  async remove(taskId: string): Promise<void> {
    if (this.actionBusy) return;
    this.actionBusy = taskId;
    const token = ++this.actionToken;
    try {
      await deleteScheduledTask(taskId);
      if (this.selectedTaskId === taskId) {
        this.selectedTaskId = null;
        this.runs = [];
      }
      await this.load();
      void this.loadNotifications();
    } catch (cause) {
      toasts.error(messageOf(cause, 'The task could not be deleted.'));
    } finally {
      if (this.actionToken === token) this.actionBusy = '';
    }
  }

  async markRead(record: NotificationRecord): Promise<void> {
    if (record.read_at_ms !== null) return;
    try {
      await markReadApi(record.id);
      this.notifications = this.notifications.map(item =>
        item.id === record.id ? { ...item, read_at_ms: Date.now() } : item
      );
      this.unread = Math.max(0, this.unread - 1);
    } catch {
      /* The next change signal refetches the durable state. */
    }
  }

  async markAllRead(): Promise<void> {
    try {
      await markAllReadApi();
      this.notifications = this.notifications.map(item => ({ ...item, read_at_ms: item.read_at_ms ?? Date.now() }));
      this.unread = 0;
    } catch (cause) {
      toasts.error(messageOf(cause, 'Notifications could not be marked read.'));
    }
  }

  async deleteNotification(record: NotificationRecord): Promise<void> {
    try {
      await deleteNotificationApi(record.id);
      this.notifications = this.notifications.filter(item => item.id !== record.id);
      this.unread = this.notifications.filter(item => item.read_at_ms === null).length;
    } catch (cause) {
      toasts.error(messageOf(cause, 'The notification could not be deleted.'));
    }
  }

  /**
   * Open the result a notification points at: its chat when it still exists,
   * otherwise the task detail, otherwise the Scheduled page.
   */
  openNotification(record: NotificationRecord): void {
    void this.markRead(record);
    this.notificationPanelOpen = false;
    if (record.conversation_id) {
      window.location.hash = `/chat/${encodeURIComponent(record.conversation_id)}`;
      return;
    }
    if (record.task_id) {
      window.location.hash = `/scheduled/${encodeURIComponent(record.task_id)}`;
      return;
    }
    window.location.hash = '/scheduled';
  }
}

export const scheduledState = new ScheduledState();
