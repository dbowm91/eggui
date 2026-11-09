import { describe, expect, it, vi } from 'vitest';
import {
  SIDEBAR_DEFAULT_WIDTH,
  SIDEBAR_MAX_WIDTH,
  SIDEBAR_MIN_WIDTH,
  applySidebarWidth,
  clampSidebarWidth,
  defaultSidebarSections,
  readSidebarSections,
  readSidebarWidth,
  visibleRecents,
  writeSidebarSections,
  writeSidebarWidth
} from './sidebar-preferences';

function memoryStorage(initial: Record<string, string> = {}) {
  const values = new Map(Object.entries(initial));
  return {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => { values.set(key, value); },
    values
  };
}

describe('sidebar width', () => {
  it('clamps to the supported range and falls back on non-finite input', () => {
    expect(clampSidebarWidth(274)).toBe(274);
    expect(clampSidebarWidth(100)).toBe(SIDEBAR_MIN_WIDTH);
    expect(clampSidebarWidth(9_999)).toBe(SIDEBAR_MAX_WIDTH);
    expect(clampSidebarWidth(Number.NaN)).toBe(SIDEBAR_DEFAULT_WIDTH);
    expect(clampSidebarWidth(Number.POSITIVE_INFINITY)).toBe(SIDEBAR_DEFAULT_WIDTH);
    expect(clampSidebarWidth(300.6)).toBe(301);
  });

  it('reads a valid stored width and ignores missing or broken values', () => {
    const storage = memoryStorage({ 'eggui.sidebarWidth': '360' });
    expect(readSidebarWidth(storage)).toBe(360);
    expect(readSidebarWidth(null)).toBe(SIDEBAR_DEFAULT_WIDTH);
    expect(readSidebarWidth(memoryStorage())).toBe(SIDEBAR_DEFAULT_WIDTH);
    expect(readSidebarWidth(memoryStorage({ 'eggui.sidebarWidth': 'wide' }))).toBe(SIDEBAR_DEFAULT_WIDTH);
    expect(readSidebarWidth(memoryStorage({ 'eggui.sidebarWidth': '-40' }))).toBe(SIDEBAR_MIN_WIDTH);
    expect(readSidebarWidth(memoryStorage({ 'eggui.sidebarWidth': '9999' }))).toBe(SIDEBAR_MAX_WIDTH);
  });

  it('survives storage that throws', () => {
    const throwing = {
      getItem: () => { throw new Error('denied'); },
      setItem: () => { throw new Error('denied'); }
    };
    expect(readSidebarWidth(throwing)).toBe(SIDEBAR_DEFAULT_WIDTH);
    expect(() => writeSidebarWidth(throwing, 300)).not.toThrow();
  });

  it('writes the clamped width', () => {
    const storage = memoryStorage();
    writeSidebarWidth(storage, 380);
    expect(storage.values.get('eggui.sidebarWidth')).toBe('380');
    writeSidebarWidth(storage, 10_000);
    expect(storage.values.get('eggui.sidebarWidth')).toBe(String(SIDEBAR_MAX_WIDTH));
  });

  it('applies the width through CSSOM instead of a style attribute', () => {
    const properties = new Map<string, string>();
    const root = { style: { setProperty: (name: string, value: string) => { properties.set(name, value); } } } as unknown as HTMLElement;
    applySidebarWidth(360, root);
    expect(properties.get('--sidebar-width')).toBe('360px');
    applySidebarWidth(9_999, root);
    expect(properties.get('--sidebar-width')).toBe(`${SIDEBAR_MAX_WIDTH}px`);
    expect(() => applySidebarWidth(360, null)).not.toThrow();
  });
});

describe('sidebar sections', () => {
  it('defaults every section to open', () => {
    expect(defaultSidebarSections).toEqual({ pinned: true, projects: true, recents: true });
    expect(readSidebarSections(null)).toEqual(defaultSidebarSections);
    expect(readSidebarSections(memoryStorage())).toEqual(defaultSidebarSections);
  });

  it('reads booleans and ignores invalid or partial data', () => {
    expect(readSidebarSections(memoryStorage({
      'eggui.sidebarSections': JSON.stringify({ pinned: false, projects: false, recents: false })
    }))).toEqual({ pinned: false, projects: false, recents: false });

    expect(readSidebarSections(memoryStorage({
      'eggui.sidebarSections': JSON.stringify({ pinned: false, projects: 'yes', recents: 1 })
    }))).toEqual({ pinned: false, projects: true, recents: true });

    expect(readSidebarSections(memoryStorage({ 'eggui.sidebarSections': 'not json' }))).toEqual(defaultSidebarSections);
    expect(readSidebarSections(memoryStorage({ 'eggui.sidebarSections': '[]' }))).toEqual(defaultSidebarSections);
    expect(readSidebarSections(memoryStorage({ 'eggui.sidebarSections': 'null' }))).toEqual(defaultSidebarSections);
  });

  it('round-trips and only writes known keys', () => {
    const storage = memoryStorage();
    writeSidebarSections(storage, { pinned: false, projects: true, recents: false });
    expect(readSidebarSections(storage)).toEqual({ pinned: false, projects: true, recents: false });
    const written = JSON.parse(storage.values.get('eggui.sidebarSections') as string);
    expect(Object.keys(written).sort()).toEqual(['pinned', 'projects', 'recents']);
  });

  it('survives storage that throws', () => {
    const throwing = {
      getItem: () => { throw new Error('denied'); },
      setItem: () => { throw new Error('denied'); }
    };
    expect(readSidebarSections(throwing)).toEqual(defaultSidebarSections);
    expect(() => writeSidebarSections(throwing, defaultSidebarSections)).not.toThrow();
  });
});

describe('visible recents', () => {
  const items = Array.from({ length: 10 }, (_value, index) => index);

  it('shows the first eight rows until expanded', () => {
    expect(visibleRecents(items, false)).toEqual([0, 1, 2, 3, 4, 5, 6, 7]);
    expect(visibleRecents(items, true)).toHaveLength(10);
    expect(visibleRecents(items, false, 3)).toEqual([0, 1, 2]);
    expect(visibleRecents(items, false, 0)).toEqual([]);
  });

  it('does not clone the array when expanded', () => {
    const spy = vi.fn();
    spy(items, true);
    expect(spy).toHaveBeenCalledWith(items, true);
    expect(visibleRecents(items, true)).toBe(items);
  });
});
