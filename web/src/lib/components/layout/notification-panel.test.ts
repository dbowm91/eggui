import { afterEach, describe, expect, it } from 'vitest';
import { cleanup, render } from '@testing-library/svelte';
import type { NotificationRecord } from '../../api';
import { scheduledState } from '../../scheduled-state.svelte';
import NotificationPanel from './NotificationPanel.svelte';

afterEach(() => {
  cleanup();
  scheduledState.notificationPanelOpen = false;
  scheduledState.notifications = [];
  scheduledState.unread = 0;
});

function notification(): NotificationRecord {
  return {
    id: 'notification-1',
    seq: 1,
    created_at_ms: Date.now(),
    title: 'Task finished',
    body: 'The scheduled task completed.',
    task_title: null,
    conversation_id: null,
    read_at_ms: null
  } as unknown as NotificationRecord;
}

describe('NotificationPanel', () => {
  it('keeps the empty message and footer without a Mark all read action', () => {
    scheduledState.notificationPanelOpen = true;
    const { getByRole, getByText, queryByRole } = render(NotificationPanel);

    expect(getByRole('dialog', { name: 'Notifications' })).toBeTruthy();
    expect(getByText(/No notifications yet/)).toBeTruthy();
    expect(queryByRole('button', { name: 'Mark all read' })).toBeNull();
    expect(getByRole('button', { name: 'Manage tasks' })).toBeTruthy();
    expect(getByRole('button', { name: 'Close' })).toBeTruthy();
  });

  it('shows Mark all read when notifications exist', () => {
    scheduledState.notificationPanelOpen = true;
    scheduledState.notifications = [notification()];
    scheduledState.unread = 1;
    const { getByRole } = render(NotificationPanel);

    expect(getByRole('button', { name: 'Mark all read' })).toBeTruthy();
  });
});
