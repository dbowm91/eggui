import type { WorkEvent } from './api';

export type WorkAspectGroup = { aspect: string | null; events: WorkEvent[] };

function normalizedAspect(event: WorkEvent): string | null {
  return event.aspect_id?.trim() || null;
}

/**
 * Group work-trace events by their optional aspect, keeping first-seen aspect
 * order and each aspect's event order. Without any aspect, the whole trace is
 * one unattributed group.
 */
export function workEventsByAspect(events: WorkEvent[]): WorkAspectGroup[] {
  if (!events.some(event => normalizedAspect(event) !== null)) {
    return [{ aspect: null, events }];
  }

  const groups: WorkAspectGroup[] = [];
  const byAspect = new Map<string | null, WorkAspectGroup>();
  for (const event of events) {
    const aspect = normalizedAspect(event);
    let group = byAspect.get(aspect);
    if (!group) {
      group = { aspect, events: [] };
      byAspect.set(aspect, group);
      groups.push(group);
    }
    group.events.push(event);
  }
  return groups;
}
