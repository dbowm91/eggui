import { describe, expect, it } from 'vitest';
import { filterTools, hasDeepResearchMention, mentionAt, withoutDeepResearchMention } from './tools';

describe('composer tools', () => {
  it('filters the default deep-research tool as the user types', () => {
    expect(filterTools('').map(tool => tool.id)).toEqual(['deepresearch', 'attach']);
    expect(filterTools('deep').map(tool => tool.id)).toEqual(['deepresearch']);
    expect(filterTools('attach').map(tool => tool.id)).toEqual(['attach']);
  });

  it('detects @ mentions only at a token boundary', () => {
    expect(mentionAt('@deep', 5)).toEqual({ start: 0, query: 'deep' });
    expect(mentionAt('Compare @dee', 12)).toEqual({ start: 8, query: 'dee' });
    expect(mentionAt('mail@deep', 9)).toBeNull();
    expect(mentionAt('Compare deep', 12)).toBeNull();
  });

  it('strips the deep-research marker for display without touching email-like text', () => {
    expect(hasDeepResearchMention('@deepresearch compare')).toBe(true);
    expect(hasDeepResearchMention('mail@deepresearch.example')).toBe(false);
    expect(withoutDeepResearchMention('@deepresearch compare runtimes')).toBe('compare runtimes');
    expect(withoutDeepResearchMention('compare @DeepResearch runtimes')).toBe('compare runtimes');
    expect(withoutDeepResearchMention('@deepresearch line one\n\nline two')).toBe('line one\n\nline two');
  });
});
