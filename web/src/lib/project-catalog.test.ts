import { describe, expect, it } from 'vitest';
import {
  defaultProjectColor,
  defaultProjectIcon,
  projectColorFor,
  projectColorKey,
  projectColors,
  projectIconFor,
  projectIcons,
  projectKeyPattern
} from './project-catalog';

describe('project catalog', () => {
  it('offers a curated icon set with unique keys and labels', () => {
    expect(projectIcons.length).toBeGreaterThanOrEqual(24);
    const keys = projectIcons.map(definition => definition.key);
    expect(new Set(keys).size).toBe(keys.length);
    for (const definition of projectIcons) {
      expect(definition.key).toMatch(projectKeyPattern);
      expect(definition.label.length).toBeGreaterThan(0);
      expect(definition.component).toBeTruthy();
    }
    expect(keys).toContain(defaultProjectIcon);
  });

  it('offers named colors only, all matching the shared key shape', () => {
    expect(projectColors.length).toBeGreaterThanOrEqual(8);
    const keys = projectColors.map(definition => definition.key);
    expect(new Set(keys).size).toBe(keys.length);
    for (const definition of projectColors) expect(definition.key).toMatch(projectKeyPattern);
    expect(keys).toContain(defaultProjectColor);
    expect(keys.some(key => key.startsWith('#'))).toBe(false);
  });

  it('resolves known keys', () => {
    expect(projectIconFor('rocket').key).toBe('rocket');
    expect(projectIconFor('rocket').label).toBe('Launch');
    expect(projectColorKey('violet')).toBe('violet');
  });

  it('falls back safely for unknown, malformed, empty, and missing keys', () => {
    for (const value of [null, undefined, '', 'unknown-icon', 'Folder', 'a b', '<script>', 'x'.repeat(40), '1folder']) {
      expect(projectIconFor(value).key).toBe(defaultProjectIcon);
      expect(projectColorKey(value)).toBe(defaultProjectColor);
    }
  });

  it('rejects keys that could carry markup or CSS', () => {
    for (const value of ['red;background:url(x)', 'a"b', "a'b", 'a\\b', 'a{b}', '#fff', 'a/b']) {
      expect(projectKeyPattern.test(value)).toBe(false);
      expect(projectColorFor(value).key).toBe(defaultProjectColor);
    }
  });
});
