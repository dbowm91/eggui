import { describe, expect, it } from 'vitest';
import { formatDayDivider, formatDuration, sameCalendarDay } from './format';

describe('message timestamps', () => {
  it('formats working durations compactly', () => {
    expect(formatDuration(0)).toBe('<1s');
    expect(formatDuration(12_400)).toBe('12s');
    expect(formatDuration(72_000)).toBe('1m 12s');
    expect(formatDuration(3_600_000)).toBe('1h');
  });

  it('groups messages by calendar day', () => {
    const morning = new Date(2026, 10, 7, 9, 0).getTime();
    const evening = new Date(2026, 10, 7, 20, 0).getTime();
    const nextDay = new Date(2026, 10, 8, 8, 0).getTime();
    expect(sameCalendarDay(morning, evening)).toBe(true);
    expect(sameCalendarDay(evening, nextDay)).toBe(false);
  });

  it('labels today and yesterday date dividers', () => {
    const now = new Date(2026, 10, 7, 12, 0).getTime();
    expect(formatDayDivider(new Date(2026, 10, 7, 9, 0).getTime(), now)).toContain('Today ·');
    expect(formatDayDivider(new Date(2026, 10, 6, 9, 0).getTime(), now)).toContain('Yesterday ·');
    expect(formatDayDivider(new Date(2025, 9, 4, 9, 0).getTime(), now)).toContain('2025');
  });
});
