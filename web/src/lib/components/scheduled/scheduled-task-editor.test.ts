import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render } from '@testing-library/svelte';
import ScheduledTaskEditor from './ScheduledTaskEditor.svelte';

afterEach(() => cleanup());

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
});
