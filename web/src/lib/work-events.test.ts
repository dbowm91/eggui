import { describe, expect, it } from 'vitest';
import type { WorkEvent } from './api';
import { workEventsByAspect } from './work-events';

function event(label: string, atMs: number, aspectId?: string | null): WorkEvent {
  return { phase: 'search', label, at_ms: atMs, aspect_id: aspectId };
}

describe('work events by aspect', () => {
  it('groups events in first-seen aspect order and keeps event order', () => {
    const groups = workEventsByAspect([
      event('Plan', 0),
      event('Search alpha', 10, 'alpha'),
      event('Search beta', 20, 'beta'),
      event('Read alpha', 30, 'alpha'),
      event('Assess beta', 40, 'beta')
    ]);

    expect(groups.map(group => group.aspect)).toEqual([null, 'alpha', 'beta']);
    expect(groups[0].events.map(item => item.label)).toEqual(['Plan']);
    expect(groups[1].events.map(item => item.label)).toEqual(['Search alpha', 'Read alpha']);
    expect(groups[2].events.map(item => item.label)).toEqual(['Search beta', 'Assess beta']);
  });

  it('trims aspects and folds blank or null aspects into Overall', () => {
    const groups = workEventsByAspect([
      event('One', 1, '  alpha  '),
      event('Two', 2, null),
      event('Three', 3, '   '),
      event('Four', 4, 'alpha')
    ]);

    expect(groups.map(group => group.aspect)).toEqual(['alpha', null]);
    expect(groups[0].events.map(item => item.label)).toEqual(['One', 'Four']);
    expect(groups[1].events.map(item => item.label)).toEqual(['Two', 'Three']);
  });

  it('returns one Overall group when no event has an aspect', () => {
    const events = [event('One', 1), event('Two', 2, null), event('Three', 3, '')];
    expect(workEventsByAspect(events)).toEqual([{ aspect: null, events }]);
  });

  it('keeps an Overall group when other events are attributed', () => {
    const groups = workEventsByAspect([
      event('Unattributed', 0),
      event('Attributed', 10, 'aspect-1')
    ]);
    expect(groups).toHaveLength(2);
    expect(groups[0]).toMatchObject({ aspect: null });
    expect(groups[0].events[0].label).toBe('Unattributed');
    expect(groups[1]).toMatchObject({ aspect: 'aspect-1' });
  });

  it('returns one empty Overall group for an empty trace', () => {
    expect(workEventsByAspect([])).toEqual([{ aspect: null, events: [] }]);
  });
});
