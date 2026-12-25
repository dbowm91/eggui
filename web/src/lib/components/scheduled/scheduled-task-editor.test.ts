import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/svelte';
import ScheduledTaskEditor from './ScheduledTaskEditor.svelte';
import type { ScheduledTask } from '../../api';

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe('ScheduledTaskEditor form controls', () => {
  it('uses app field classes and relies on the native select chevron', () => {
    render(ScheduledTaskEditor, {
      props: {
        open: true,
        task: null,
        defaultTimezone: 'UTC',
        onClose: vi.fn(),
        onSaved: vi.fn()
      }
    });

    const form = document.querySelector('.task-editor-body');
    expect(form).not.toBeNull();
    for (const input of form!.querySelectorAll<HTMLInputElement>('input:not([type="checkbox"])')) {
      expect(input.classList.contains('input')).toBe(true);
    }
    for (const select of form!.querySelectorAll('select')) {
      expect(select.classList.contains('select')).toBe(true);
    }
    expect(form!.querySelector('textarea')?.classList.contains('textarea')).toBe(true);
    expect(form!.querySelector('.task-select-wrap')).toBeNull();
    expect(form!.querySelector('svg[class*="chevron"]')).toBeNull();
  });

  it('shows the remaining minutes when editing a one-time task', () => {
    const now = Date.parse('2026-12-01T12:00:00Z');
    vi.useFakeTimers();
    vi.setSystemTime(now);
    const task: ScheduledTask = {
      id: 'task-once',
      title: 'One-off reminder',
      instructions: 'Check the release.',
      conversation_id: 'conv-1',
      schedule_kind: 'once',
      timezone: 'UTC',
      minute_of_hour: null,
      time_of_day_minutes: null,
      weekday_mask: null,
      day_of_month: null,
      once_at_ms: now + 125 * 60_000,
      end_at_ms: null,
      next_run_at_ms: now + 125 * 60_000,
      state: 'active',
      pause_reason: null,
      model_connection_id: 'conn',
      model_id: 'model',
      web_search: false,
      notification_mode: 'always',
      consecutive_failures: 0,
      run_count: 0,
      last_run_at_ms: null,
      last_success_at_ms: null,
      created_at_ms: 0,
      updated_at_ms: 0,
      schedule_summary: 'Once',
    };
    render(ScheduledTaskEditor, {
      props: { open: true, task, defaultTimezone: 'UTC', onClose: vi.fn(), onSaved: vi.fn() }
    });
    const input = screen.getByLabelText('Run in minutes') as HTMLInputElement;
    expect(input.value).toBe('125');
  });
});
