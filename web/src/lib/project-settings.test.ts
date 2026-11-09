import { describe, expect, it } from 'vitest';
import {
  byteLength,
  projectInstructionsLimitBytes,
  projectNameLimitBytes,
  projectPatch,
  validateProjectDraft,
  type ProjectDraft
} from './project-settings.svelte';
import type { Folder } from './api';

const folder: Folder = {
  id: 'f1',
  name: 'Alpha',
  created_at_ms: 1,
  memory_mode: 'project_only',
  pinned: false,
  icon: 'folder',
  color: 'slate',
  instructions: null
};

function draft(overrides: Partial<ProjectDraft> = {}): ProjectDraft {
  return {
    name: 'Alpha',
    icon: 'folder',
    color: 'slate',
    instructions: '',
    memoryMode: 'project_only',
    ...overrides
  };
}

describe('project draft validation', () => {
  it('requires a non-blank name', () => {
    expect(validateProjectDraft(draft({ name: '' }))).toBe('A project needs a name.');
    expect(validateProjectDraft(draft({ name: '   ' }))).toBe('A project needs a name.');
  });

  it('bounds the name in bytes, not characters', () => {
    expect(validateProjectDraft(draft({ name: 'a'.repeat(projectNameLimitBytes) }))).toBe('');
    expect(validateProjectDraft(draft({ name: 'a'.repeat(projectNameLimitBytes + 1) }))).toBe('The project name is too long.');
    // A multi-byte name can be over the byte bound while under the character count.
    const multiByte = 'é'.repeat(41);
    expect(multiByte.length).toBeLessThan(projectNameLimitBytes);
    expect(byteLength(multiByte)).toBe(82);
    expect(validateProjectDraft(draft({ name: multiByte }))).toBe('The project name is too long.');
  });

  it('bounds instructions to the byte limit and ignores surrounding whitespace', () => {
    expect(validateProjectDraft(draft({ instructions: 'a'.repeat(projectInstructionsLimitBytes) }))).toBe('');
    expect(validateProjectDraft(draft({ instructions: 'a'.repeat(projectInstructionsLimitBytes + 1) }))).toBe('Project instructions are too long.');
    expect(validateProjectDraft(draft({ instructions: `  ${'a'.repeat(projectInstructionsLimitBytes)}  ` }))).toBe('');
  });

  it('accepts a draft that changes nothing', () => {
    expect(validateProjectDraft(draft())).toBe('');
  });
});

describe('project patch', () => {
  it('is empty when nothing changed', () => {
    expect(projectPatch(folder, draft())).toEqual({});
    expect(projectPatch({ ...folder, instructions: 'Keep it short.' }, draft({ instructions: '  Keep it short.  ' }))).toEqual({});
  });

  it('sends only the changed fields and trims text', () => {
    expect(projectPatch(folder, draft({ name: '  Renamed  ' }))).toEqual({ name: 'Renamed' });
    expect(projectPatch(folder, draft({ icon: 'rocket' }))).toEqual({ icon: 'rocket' });
    expect(projectPatch(folder, draft({ color: 'violet' }))).toEqual({ color: 'violet' });
    expect(projectPatch(folder, draft({ instructions: '  Use bullets.  ' }))).toEqual({ instructions: 'Use bullets.' });
    expect(projectPatch(folder, draft({ memoryMode: 'off' }))).toEqual({ memory_mode: 'off' });
  });

  it('clears instructions with an empty value', () => {
    const withInstructions = { ...folder, instructions: 'Old text' };
    expect(projectPatch(withInstructions, draft({ instructions: '   ' }))).toEqual({ instructions: '' });
  });

  it('combines changed fields into one patch', () => {
    const patch = projectPatch(folder, draft({
      name: 'Renamed',
      icon: 'leaf',
      color: 'teal',
      instructions: 'New text',
      memoryMode: 'inherit_global'
    }));
    expect(patch).toEqual({
      name: 'Renamed',
      icon: 'leaf',
      color: 'teal',
      instructions: 'New text',
      memory_mode: 'inherit_global'
    });
  });
});
