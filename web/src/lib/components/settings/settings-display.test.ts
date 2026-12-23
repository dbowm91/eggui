import { describe, expect, it } from 'vitest';
import {
  CAPABILITY_COLLAPSED_LIMIT,
  filterCapabilityRows,
  visibleCapabilityRows,
  shouldShowSectionIndex,
  webSearchStatusLabel
} from './settings-display';

function capabilityRows() {
  return Array.from({ length: 70 }, (_, index) => ({
    key: String(index),
    model: `model-${String(index).padStart(2, '0')}`,
    connection: `connection-${index}`,
    detected: index === 69 ? 'image support' : 'unknown',
    source: index === 69 ? 'provider-metadata' : 'unknown',
    override: index === 69 ? 'images_blocked' : ''
  }));
}

describe('settings display helpers', () => {
  it('filters all 70 capability rows, including matches beyond the collapsed slice', () => {
    const rows = capabilityRows();
    const collapsed = visibleCapabilityRows(rows, '', false);
    expect(CAPABILITY_COLLAPSED_LIMIT).toBe(6);
    expect(collapsed).toHaveLength(6);

    for (const query of ['model-69', 'connection-69', 'image support', 'provider-metadata', 'images_blocked']) {
      const matches = filterCapabilityRows(rows, query);
      expect(matches.map(row => row.key)).toEqual(['69']);
      expect(visibleCapabilityRows(matches, query, false)).toEqual(matches);
    }
  });

  it('hides a single-section Coding jump strip and retains it for multi-section tabs', () => {
    expect(shouldShowSectionIndex(1)).toBe(false);
    expect(shouldShowSectionIndex(2)).toBe(true);
  });

  it('reveals all capability rows when expanded and limits them again when collapsed', () => {
    const rows = capabilityRows();
    expect(visibleCapabilityRows(rows, '', true)).toHaveLength(70);
    expect(visibleCapabilityRows(rows, '', false)).toHaveLength(6);
    expect(filterCapabilityRows(rows, 'not present')).toEqual([]);
  });

  it('labels effective web-search availability without changing the preference', () => {
    expect(webSearchStatusLabel(true, true)).toBe('On');
    expect(webSearchStatusLabel(true, false)).toBe('On · service unavailable');
    expect(webSearchStatusLabel(false, true)).toBe('Off');
    expect(webSearchStatusLabel(false, false)).toBe('Off');
  });
});
