import { describe, expect, it, vi } from 'vitest';
import {
  codingArtifactNames,
  codingWorkspaceErrorMessage,
  codingWorkspaceSettingsPatch,
  codingWorkspaceSettingsValues,
  codingWorkspaceStateBadge,
  codingWorkspaceStateLabel,
  isCodingArtifactName,
  scanCodingWorkspaceArtifacts,
  validateCodingWorkspaceSettings,
  type CodingWorkspaceSettingsDraft,
  type CodingWorkspaceSettingsValues
} from './coding-workspaces';
import type { CodingWorkspaceFiles } from './api';

const valid: CodingWorkspaceSettingsDraft = {
  ttlDays: 30,
  maxWorkspaces: 8,
  maxRunning: 2,
  idleStopMinutes: 15,
  cpus: 2,
  memoryMb: 4096,
  homeMb: 2048
};

const current: CodingWorkspaceSettingsValues = {
  ttlDays: 30,
  maxWorkspaces: 8,
  maxRunning: 2,
  idleStopMinutes: 15,
  cpus: 2,
  memoryMb: 4096,
  homeMb: 2048
};

function listing(path: string, entries: CodingWorkspaceFiles['entries']): CodingWorkspaceFiles {
  return { path, entries, truncated: false };
}

describe('coding workspace settings validation', () => {
  it('accepts the documented ranges and both zero sentinels', () => {
    expect(validateCodingWorkspaceSettings(valid)).toEqual({});
    expect(validateCodingWorkspaceSettings({ ...valid, ttlDays: 0, idleStopMinutes: 0 })).toEqual({});
    expect(validateCodingWorkspaceSettings({ ...valid, ttlDays: 3650, maxWorkspaces: 32, maxRunning: 4 })).toEqual({});
    expect(validateCodingWorkspaceSettings({ ...valid, cpus: 16, memoryMb: 1024, homeMb: 65536 })).toEqual({});
  });

  it('rejects out-of-range values with the exact bounds in the message', () => {
    expect(validateCodingWorkspaceSettings({ ...valid, ttlDays: 3651 }).ttlDays).toContain('0 to 3650');
    expect(validateCodingWorkspaceSettings({ ...valid, maxWorkspaces: 0 }).maxWorkspaces).toContain('1 to 32');
    expect(validateCodingWorkspaceSettings({ ...valid, maxRunning: 5 }).maxRunning).toContain('1 to 4');
    expect(validateCodingWorkspaceSettings({ ...valid, idleStopMinutes: 241 }).idleStopMinutes).toContain('0 to 240');
    expect(validateCodingWorkspaceSettings({ ...valid, cpus: 0 }).cpus).toContain('1 to 16');
    expect(validateCodingWorkspaceSettings({ ...valid, homeMb: 500 }).homeMb).toContain('512–65536');
  });

  it('rejects memory that is not a multiple of 256 or is empty', () => {
    expect(validateCodingWorkspaceSettings({ ...valid, memoryMb: 4097 }).memoryMb).toContain('steps of 256');
    expect(validateCodingWorkspaceSettings({ ...valid, memoryMb: 1023 }).memoryMb).toContain('steps of 256');
    expect(validateCodingWorkspaceSettings({ ...valid, memoryMb: '' }).memoryMb).toBeTruthy();
    expect(validateCodingWorkspaceSettings({ ...valid, cpus: 2.5 }).cpus).toBeTruthy();
    expect(validateCodingWorkspaceSettings({ ...valid, cpus: undefined }).cpus).toBeTruthy();
  });

  it('only patches fields that changed', () => {
    expect(codingWorkspaceSettingsPatch(valid, current)).toEqual({});
    const patch = codingWorkspaceSettingsPatch(
      { ...valid, ttlDays: 0, memoryMb: 8192 },
      current
    );
    expect(patch).toEqual({
      coding_workspace_ttl_days: 0,
      coding_workspace_memory_mb: 8192
    });
  });

  it('normalizes a string draft to numbers', () => {
    expect(codingWorkspaceSettingsValues({
      ttlDays: '7',
      maxWorkspaces: '4',
      maxRunning: '1',
      idleStopMinutes: '30',
      cpus: '4',
      memoryMb: '8192',
      homeMb: '4096'
    })).toEqual({
      ttlDays: 7,
      maxWorkspaces: 4,
      maxRunning: 1,
      idleStopMinutes: 30,
      cpus: 4,
      memoryMb: 8192,
      homeMb: 4096
    });
  });
});

describe('coding workspace presentation', () => {
  it('labels every state and colors the actionable ones', () => {
    expect(codingWorkspaceStateLabel('creating')).toBe('Creating');
    expect(codingWorkspaceStateLabel('stopped')).toBe('Stopped');
    expect(codingWorkspaceStateLabel('running')).toBe('Running');
    expect(codingWorkspaceStateLabel('error')).toBe('Error');
    expect(codingWorkspaceStateLabel('deleting')).toBe('Deleting');
    expect(codingWorkspaceStateLabel('deleted')).toBe('Deleted');
    expect(codingWorkspaceStateBadge('running')).toBe('badge--success');
    expect(codingWorkspaceStateBadge('error')).toBe('badge--danger');
    expect(codingWorkspaceStateBadge('creating')).toBe('badge--accent');
    expect(codingWorkspaceStateBadge('deleting')).toBe('badge--warning');
    expect(codingWorkspaceStateBadge('stopped')).toBe('');
  });

  it('maps runtime_not_ready to a Settings pointer without inventing a ready runtime', () => {
    const cause = Object.assign(new Error('runtime_not_ready'), { code: 'runtime_not_ready' });
    const message = codingWorkspaceErrorMessage(cause);
    expect(message).toContain('runtime is not ready');
    expect(message).toContain('Settings');
    expect(codingWorkspaceErrorMessage(new Error('boom'))).toBe('boom');
    expect(codingWorkspaceErrorMessage(null)).toBe('The request could not be completed.');
  });

  it('knows the artifact directory names', () => {
    expect(codingArtifactNames).toContain('node_modules');
    expect(isCodingArtifactName('.venv')).toBe(true);
    expect(isCodingArtifactName('src')).toBe(false);
  });
});

describe('bounded artifact scan', () => {
  it('finds artifact directories at the root and one level down', async () => {
    const fetchDirectory = vi.fn(async (path: string) => {
      if (path === '') {
        return listing('', [
          { name: 'node_modules', kind: 'dir', bytes: 0, modified_at_ms: null },
          { name: 'app', kind: 'dir', bytes: 0, modified_at_ms: null },
          { name: 'README.md', kind: 'file', bytes: 12, modified_at_ms: null }
        ]);
      }
      if (path === 'app') {
        return listing('app', [
          { name: 'dist', kind: 'dir', bytes: 0, modified_at_ms: null },
          { name: 'src', kind: 'dir', bytes: 0, modified_at_ms: null }
        ]);
      }
      return listing(path, []);
    });

    const tree = await scanCodingWorkspaceArtifacts(fetchDirectory);
    expect(tree.artifacts.map(artifact => artifact.path)).toEqual(['node_modules', 'app/dist']);
    expect(tree.root.map(entry => entry.name)).toEqual(['node_modules', 'app', 'README.md']);
    expect(tree.truncated).toBe(false);
    expect(fetchDirectory).toHaveBeenCalledWith('');
    expect(fetchDirectory).toHaveBeenCalledWith('app');
  });

  it('stops at the listing bound and says so', async () => {
    const fetchDirectory = vi.fn(async (path: string) => listing(path, [
      { name: 'one', kind: 'dir', bytes: 0, modified_at_ms: null },
      { name: 'two', kind: 'dir', bytes: 0, modified_at_ms: null }
    ]));
    const tree = await scanCodingWorkspaceArtifacts(fetchDirectory, { maxListings: 2 });
    expect(tree.listings).toBe(2);
    expect(tree.truncated).toBe(true);
  });

  it('reports a failed listing as truncated instead of guessing', async () => {
    const fetchDirectory = vi.fn(async () => null);
    const tree = await scanCodingWorkspaceArtifacts(fetchDirectory);
    expect(tree.root).toEqual([]);
    expect(tree.artifacts).toEqual([]);
    expect(tree.truncated).toBe(true);
  });
});
