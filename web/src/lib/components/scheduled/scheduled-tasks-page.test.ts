import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, within } from '@testing-library/svelte';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return {
    ...actual,
    scheduledTasks: vi.fn(),
    scheduledTaskRuns: vi.fn()
  };
});

import ScheduledTasksPage from './ScheduledTasksPage.svelte';
import * as api from '../../api';
import { app } from '../../app-state.svelte';
import { router } from '../../router.svelte';
import { scheduledState } from '../../scheduled-state.svelte';
import type { ScheduledTask } from '../../api';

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

beforeEach(() => {
  router.route = { name: 'scheduled', taskId: null };
  vi.mocked(api.scheduledTasks).mockResolvedValue([task()]);
  vi.mocked(api.scheduledTaskRuns).mockResolvedValue([]);
  scheduledState.reset();
  app.scheduledTasksEnabled = true;
  app.taskTimezone = 'UTC';
});

afterEach(() => {
  cleanup();
  scheduledState.reset();
  router.route = { name: 'chat', conversationId: null };
  vi.restoreAllMocks();
});

describe('Scheduled tasks page action controls', () => {
  it('disables every task menu action while any scheduled action is busy', async () => {
    scheduledState.actionBusy = 'other-task';
    render(ScheduledTasksPage);
    await screen.findByText('Codex reset watch');

    await fireEvent.click(screen.getByRole('button', { name: 'Task actions for Codex reset watch' }));
    const menu = screen.getByRole('menu');
    for (const name of ['Edit', 'Pause', 'Run now', 'Stop current run', 'Delete']) {
      const item = within(menu).getByRole('menuitem', { name }) as HTMLButtonElement;
      expect(item.disabled, name).toBe(true);
    }
  });

  it('disables the detail actions while any scheduled action is busy', async () => {
    router.route = { name: 'scheduled', taskId: 'task-1' };
    scheduledState.actionBusy = 'other-task';
    render(ScheduledTasksPage);
    const detail = await screen.findByRole('region', { name: 'Codex reset watch' });

    for (const name of ['Edit', 'Pause', 'Run now']) {
      const button = within(detail).getByRole('button', { name }) as HTMLButtonElement;
      expect(button.disabled, name).toBe(true);
    }
  });

  it('keeps the detail actions enabled when no scheduled action is busy', async () => {
    router.route = { name: 'scheduled', taskId: 'task-1' };
    render(ScheduledTasksPage);
    const detail = await screen.findByRole('region', { name: 'Codex reset watch' });

    for (const name of ['Edit', 'Pause', 'Run now']) {
      const button = within(detail).getByRole('button', { name }) as HTMLButtonElement;
      expect(button.disabled, name).toBe(false);
    }
  });
});
