import { describe, expect, it } from 'vitest';
import { pageTaskItemText, pageTaskItems, parsePageTaskItemLine } from './page-task-items';

describe('parsePageTaskItemLine', () => {
  it('reads an unchecked item', () => {
    expect(parsePageTaskItemLine('- [ ] alpha')).toEqual({ markerStart: 2, text: 'alpha', checked: false });
  });

  it('reads a checked item', () => {
    expect(parsePageTaskItemLine('- [x] beta')).toEqual({ markerStart: 2, text: 'beta', checked: true });
  });

  it('accepts an upper case marker and a star bullet', () => {
    expect(parsePageTaskItemLine('* [X] gamma')).toEqual({ markerStart: 2, text: 'gamma', checked: true });
  });

  it('accepts no space after the bracket', () => {
    expect(parsePageTaskItemLine('- [ ]delta')).toEqual({ markerStart: 2, text: 'delta', checked: false });
  });

  it('refuses a bullet with no separator', () => {
    expect(parsePageTaskItemLine('-[ ] delta')).toBeNull();
  });

  it('refuses a malformed marker', () => {
    expect(parsePageTaskItemLine('- [  ] delta')).toBeNull();
    expect(parsePageTaskItemLine('- [y] delta')).toBeNull();
  });

  it('reads an indented item', () => {
    expect(parsePageTaskItemLine('  - [ ] nested')).toEqual({ markerStart: 4, text: 'nested', checked: false });
  });

  it('trims the item text', () => {
    expect(parsePageTaskItemLine('- [ ]   spaced out   ')?.text).toBe('spaced out');
  });
});

describe('pageTaskItems', () => {
  it('returns every item with its zero-based line', () => {
    const items = pageTaskItems('intro\n- [ ] one\n- [x] two\n');
    expect(items.map(item => [item.line, item.text, item.checked])).toEqual([
      [1, 'one', false],
      [2, 'two', true]
    ]);
  });

  it('skips a task item inside a code fence', () => {
    const items = pageTaskItems('```\n- [ ] hidden\n```\n- [ ] shown\n');
    expect(items.map(item => item.text)).toEqual(['shown']);
  });

  it('skips a task item inside a fence closed by a longer run', () => {
    const items = pageTaskItems('````\n- [ ] hidden\n````\n');
    expect(items).toEqual([]);
  });

  it('reads a task item after a closed fence', () => {
    const items = pageTaskItems('```\ncode\n```\n- [ ] after\n');
    expect(items.map(item => [item.line, item.text])).toEqual([[3, 'after']]);
  });
});

describe('pageTaskItemText', () => {
  it('returns the guard text of an item line', () => {
    expect(pageTaskItemText('- [ ] one\n- [x] two', 1)).toBe('two');
  });

  it('returns null for a line that is not an item', () => {
    expect(pageTaskItemText('plain text', 0)).toBeNull();
    expect(pageTaskItemText('plain text', 7)).toBeNull();
  });
});
