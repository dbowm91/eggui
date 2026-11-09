/** Bounded per-widget log retention. Nothing here leaves the browser. */

export const WIDGET_LOG_MAX_ENTRIES = 50;
export const WIDGET_LOG_MESSAGE_CHARS = 200;
export const WIDGET_LOG_LEVEL_CHARS = 20;
/** Entries shown by the closed and fallback cards. */
export const WIDGET_LOG_VISIBLE_ENTRIES = 3;

export type WidgetLogEntry = {
  level: string;
  message: string;
};

/**
 * Append one entry and keep only the newest `max` entries. Returns a new array
 * so Svelte state updates stay explicit.
 */
export function appendWidgetLogEntry(
  entries: WidgetLogEntry[],
  entry: { level: string; message: string },
  max = WIDGET_LOG_MAX_ENTRIES
): WidgetLogEntry[] {
  const next = [
    ...entries,
    {
      level: bounded(entry.level, WIDGET_LOG_LEVEL_CHARS, 'info'),
      message: bounded(entry.message, WIDGET_LOG_MESSAGE_CHARS)
    }
  ];
  const limit = Math.max(1, max);
  return next.length > limit ? next.slice(next.length - limit) : next;
}

/** The newest entries, oldest first, for the card's `<details>` block. */
export function recentWidgetLogEntries(
  entries: WidgetLogEntry[],
  count = WIDGET_LOG_VISIBLE_ENTRIES
): WidgetLogEntry[] {
  const limit = Math.max(0, count);
  return limit === 0 ? [] : entries.slice(-limit);
}

function bounded(value: unknown, limit: number, fallback = ''): string {
  if (typeof value !== 'string') return fallback;
  const chars = Array.from(value.trim());
  if (!chars.length) return fallback;
  return chars.length > limit ? chars.slice(0, limit).join('') : chars.join('');
}
