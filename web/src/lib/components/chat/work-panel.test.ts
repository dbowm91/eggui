import { afterEach, describe, expect, it } from 'vitest';
import { cleanup, render } from '@testing-library/svelte';
import WorkPanel from './WorkPanel.svelte';
import type { WorkEvent } from '../../api';

afterEach(() => cleanup());

function codingEvent(label: string, index: number): WorkEvent {
  return { phase: 'coding', label, at_ms: index };
}

describe('WorkPanel coding activity', () => {
  it('labels coding rows and keeps other phases unchanged', () => {
    const { container, getByText } = render(WorkPanel, {
      props: {
        events: [
          { phase: 'search', label: 'Searching the web', at_ms: 0 },
          codingEvent('Writing src/game.ts', 1)
        ]
      }
    });
    expect(getByText('Searching the web')).toBeTruthy();
    expect(getByText('Writing src/game.ts')).toBeTruthy();
    expect(container.querySelectorAll('.work-events li.is-coding')).toHaveLength(1);
    expect(container.querySelectorAll('.work-phase')).toHaveLength(1);
  });

  it('trims a long coding label and renders at most 120 rows for one call', () => {
    const events = Array.from({ length: 130 }, (_, index) =>
      codingEvent(index === 0 ? `x${'y'.repeat(400)}` : `step ${index}`, index)
    );
    const { container, getByText } = render(WorkPanel, { props: { events } });
    const rows = container.querySelectorAll('.work-events li');
    expect(rows).toHaveLength(120);
    const firstLabel = rows[0].querySelector('span:not(.work-phase)')?.textContent ?? '';
    expect(Array.from(firstLabel)).toHaveLength(240);
    expect(getByText('Additional steps are omitted.')).toBeTruthy();
  });
});

describe('WorkPanel workspace activity', () => {
  it('marks a workspace row without touching a coding row', () => {
    const { container, getByText } = render(WorkPanel, {
      props: {
        events: [
          { phase: 'workspace', label: 'read docs/readme.md', at_ms: 0 },
          codingEvent('Writing src/game.ts', 1)
        ]
      }
    });
    expect(getByText('read docs/readme.md')).toBeTruthy();
    expect(container.querySelectorAll('.work-events li.is-workspace')).toHaveLength(1);
    expect(container.querySelectorAll('.work-events li.is-coding')).toHaveLength(1);
    expect(container.querySelectorAll('.work-phase').length).toBe(2);
  });

  it('keeps an exec label as plain one-line text', () => {
    const { getByText } = render(WorkPanel, {
      props: {
        events: [{ phase: 'workspace', label: 'exec npm test', at_ms: 0 }]
      }
    });
    expect(getByText('exec npm test')).toBeTruthy();
  });
});
