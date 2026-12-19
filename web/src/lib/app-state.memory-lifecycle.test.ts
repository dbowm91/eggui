import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('./api', async importOriginal => {
  const actual = await importOriginal<typeof import('./api')>();
  return {
    ...actual,
    memories: vi.fn(),
    memoryStatus: vi.fn(),
    updateMemory: vi.fn()
  };
});

import * as api from './api';
import { app } from './app-state.svelte';
import type { MemoryListEntry, MemoryStatusOverview } from './client-api.generated';

const status = {
  memory_enabled: true,
  auto_capture: true,
  sensitive_auto_capture: false,
  global_items: 1,
  project_items: 0,
  jobs: { queued: 0, running: 0, failed: 0, done: 0, cancelled: 0 }
} as MemoryStatusOverview;

function row(cold: boolean): MemoryListEntry {
  return { id: 'm1', cold } as MemoryListEntry;
}

beforeEach(() => {
  app.memories = [row(false)];
  app.memoryStatus = null;
  app.memoryLifecycleBusy = {};
  app.memoryLifecycleError = {};
  app.memoryQuery = '';
  app.memoryScopeFilter = 'all';
  app.memoryStatusFilter = 'active';
  app.memoryConsolidateTarget = 'global';
  app.folders = [];
  vi.mocked(api.updateMemory).mockResolvedValue(row(true) as never);
  vi.mocked(api.memories).mockResolvedValue([row(true)] as never);
  vi.mocked(api.memoryStatus).mockResolvedValue(status);
});

afterEach(() => {
  vi.restoreAllMocks();
  app.memories = [];
  app.memoryStatus = null;
  app.memoryLifecycleBusy = {};
  app.memoryLifecycleError = {};
  app.memoryConsolidateTarget = 'global';
  app.folders = [];
});

describe('memory lifecycle state', () => {
  it('requests global health and labels a legacy unfiltered response as global', async () => {
    const legacyStatus = { ...status, health: { folder_id: null } } as unknown as MemoryStatusOverview;
    vi.mocked(api.memoryStatus).mockResolvedValue(legacyStatus);

    await app.loadMemoryStatus();

    expect(api.memoryStatus).toHaveBeenCalledWith({ scope: 'global' });
    expect(app.memoryHealthScopeLabel).toBe('Global memory');
  });

  it('refreshes health for the selected project and labels it with the project name', async () => {
    app.folders = [{ id: 'folder-1', name: 'Northstar' } as never];
    const projectStatus = {
      ...status,
      health: { scope: 'project', folder_id: 'folder-1' }
    } as unknown as MemoryStatusOverview;
    vi.mocked(api.memoryStatus).mockResolvedValue(projectStatus);

    await app.selectMemoryConsolidateTarget('folder-1');

    expect(app.memoryConsolidateTarget).toBe('folder-1');
    expect(api.memoryStatus).toHaveBeenCalledWith({ scope: 'project', folder_id: 'folder-1' });
    expect(app.memoryHealthScopeLabel).toBe('Project memory · Northstar');
  });
  it('patches the server before reloading rows and health', async () => {
    const calls: string[] = [];
    vi.mocked(api.updateMemory).mockImplementation(async () => { calls.push('patch'); return row(true) as never; });
    vi.mocked(api.memories).mockImplementation(async () => { calls.push('list'); return [row(true)] as never; });
    vi.mocked(api.memoryStatus).mockImplementation(async () => { calls.push('status'); return status; });

    await expect(app.changeMemoryLifecycle('m1', { cold: true })).resolves.toBe(true);

    expect(calls).toEqual(['patch', 'list', 'status']);
    expect(api.updateMemory).toHaveBeenCalledWith('m1', { cold: true });
    expect(app.memories[0].cold).toBe(true);
    expect(app.memoryLifecycleBusy.m1).toBe(false);
  });

  it('keeps the loaded row and exposes a server refusal without optimism', async () => {
    vi.mocked(api.updateMemory).mockRejectedValueOnce(new Error('The successor is protected.'));

    await expect(app.changeMemoryLifecycle('m1', { restore: true })).resolves.toBe(false);

    expect(app.memories[0].cold).toBe(false);
    expect(app.memoryLifecycleError.m1).toBe('The successor is protected.');
    expect(api.memories).not.toHaveBeenCalled();
  });
});
