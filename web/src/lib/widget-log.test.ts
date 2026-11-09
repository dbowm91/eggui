import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  appendWidgetLogEntry,
  recentWidgetLogEntries,
  WIDGET_LOG_MAX_ENTRIES,
  WIDGET_LOG_MESSAGE_CHARS,
  type WidgetLogEntry
} from './widget-log';

afterEach(() => vi.restoreAllMocks());

function entries(count: number): WidgetLogEntry[] {
  return Array.from({ length: count }, (_, index) => ({
    level: 'info',
    message: `entry ${index}`
  }));
}

describe('widget log retention', () => {
  it('caps the buffer at 50 entries and keeps the newest', () => {
    let log: WidgetLogEntry[] = [];
    for (let index = 0; index < 60; index += 1) {
      log = appendWidgetLogEntry(log, { level: 'info', message: `entry ${index}` });
    }

    expect(log).toHaveLength(WIDGET_LOG_MAX_ENTRIES);
    expect(log[0].message).toBe('entry 10');
    expect(log[log.length - 1].message).toBe('entry 59');
  });

  it('bounds the message to 200 characters and the level to 20', () => {
    const log = appendWidgetLogEntry([], {
      level: 'w'.repeat(40),
      message: 'x'.repeat(500)
    });

    expect(log).toHaveLength(1);
    expect(log[0].level).toHaveLength(20);
    expect(log[0].message).toHaveLength(WIDGET_LOG_MESSAGE_CHARS);
  });

  it('drops non-string and blank messages to an empty bound', () => {
    const log = appendWidgetLogEntry([], { level: '', message: '   ' });
    expect(log[0]).toEqual({ level: 'info', message: '' });
  });

  it('shows only the newest three entries', () => {
    const recent = recentWidgetLogEntries(entries(10));
    expect(recent.map(entry => entry.message)).toEqual(['entry 7', 'entry 8', 'entry 9']);
    expect(recentWidgetLogEntries([], 3)).toEqual([]);
  });

  it('never writes to the console itself, so nothing reaches the server log', () => {
    const debug = vi.spyOn(console, 'debug').mockImplementation(() => {});
    const info = vi.spyOn(console, 'info').mockImplementation(() => {});
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    const error = vi.spyOn(console, 'error').mockImplementation(() => {});

    const log = appendWidgetLogEntry([], { level: 'error', message: 'widget failure' });

    expect(log).toHaveLength(1);
    expect(debug).not.toHaveBeenCalled();
    expect(info).not.toHaveBeenCalled();
    expect(warn).not.toHaveBeenCalled();
    expect(error).not.toHaveBeenCalled();
  });
});
