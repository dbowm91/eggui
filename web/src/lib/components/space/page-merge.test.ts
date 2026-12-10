import { describe, expect, it } from 'vitest';
import { mergeAppendedDraft } from './page-merge';

describe('mergeAppendedDraft', () => {
  it('appends an agent addition to the owner draft', () => {
    const result = mergeAppendedDraft('Base.\n', 'Base.\n\n## New\n', 'Base.\nOwner edit.\n');
    expect(result.ok).toBe(true);
    if (!result.ok) return;
    expect(result.appended).toBe('\n## New\n');
    expect(result.merged).toBe('Base.\nOwner edit.\n\n## New\n');
  });

  it('refuses a head that changed more than the end of the base', () => {
    const result = mergeAppendedDraft('Base.\n', 'Changed.\n\n## New\n', 'Base.\nOwner edit.\n');
    expect(result).toEqual({ ok: false, reason: 'not_an_append' });
  });

  it('refuses a head that adds nothing', () => {
    const result = mergeAppendedDraft('Base.\n', 'Base.\n', 'Owner edit.\n');
    expect(result).toEqual({ ok: false, reason: 'nothing_appended' });
  });

  it('refuses a draft that is already the head', () => {
    const result = mergeAppendedDraft('Base.\n', 'Base.\n\n## New\n', 'Base.\n\n## New\n');
    expect(result).toEqual({ ok: false, reason: 'already_reloaded' });
  });

  it('merges into an untouched draft when the base is empty', () => {
    const result = mergeAppendedDraft('', '## New\n', '');
    expect(result.ok).toBe(true);
    if (!result.ok) return;
    expect(result.merged).toBe('## New\n');
  });
});
