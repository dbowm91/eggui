import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { app } from './app-state.svelte';
import { toasts } from './toasts.svelte';
import type { AppSettings, CodingWorkspace } from './api';

function workspace(overrides: Partial<CodingWorkspace> = {}): CodingWorkspace {
  return {
    id: 'ws_1',
    title: 'Payments prototype',
    state: 'stopped',
    conversation_id: null,
    runtime_version: null,
    bytes: 2048,
    bytes_measured_at_ms: null,
    created_at_ms: 1,
    last_used_at_ms: 2,
    deleted_at_ms: null,
    last_error: null,
    active: false,
    ...overrides
  };
}

function settings(overrides: Partial<AppSettings> = {}): AppSettings {
  return {
    web_search_enabled: true,
    memory_enabled: true,
    memory_auto_capture: true,
    memory_sensitive_auto_capture: false,
    web_search_max_tier: 'thorough',
    web_search_standard_deadline_seconds: 120,
    web_search_thorough_deadline_seconds: 600,
    deep_research_deadline_seconds: 1200,
    web_search_subagent_enabled: true,
    web_search_subagent_model: '',
    web_search_subagent_max_global: 4,
    web_search_subagent_max_per_run: 2,
    coding_workspace_ttl_days: 0,
    coding_max_workspaces: 8,
    coding_max_running_workspaces: 2,
    coding_idle_stop_minutes: 15,
    coding_workspace_cpus: 2,
    coding_workspace_memory_mb: 4096,
    coding_workspace_home_mb: 2048,
    ...overrides
  };
}

type Route = (url: string, init?: RequestInit) => Response;
const storage = { live: 1, running: 0, deleted: 0, bytes: 4096 };

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });
}

function stubFetch(route: Route) {
  const mock = vi.fn((url: string, init?: RequestInit) => Promise.resolve(route(url, init)));
  vi.stubGlobal('fetch', mock);
  return mock;
}

/** Every list load asks for the rows and the storage summary. */
function workspaceRoute(rows: CodingWorkspace[], summary = storage): Route {
  return url => {
    if (url === '/api/v1/coding/workspaces/storage') return json(summary);
    if (url.startsWith('/api/v1/coding/workspaces?include_deleted=')) return json({ workspaces: rows });
    return json({});
  };
}

beforeEach(() => {
  toasts.clear();
  app.codingWorkspaces = [];
  app.codingWorkspacesIncludeDeleted = false;
  app.codingWorkspacesLoading = false;
  app.codingWorkspacesLoaded = false;
  app.codingWorkspacesError = '';
  app.codingWorkspaceStorage = null;
  app.codingWorkspaceBusy = '';
  app.codingWorkspaceFiles = null;
  app.codingWorkspaceFilesPath = '';
  app.codingWorkspaceFilesBusy = false;
  app.codingWorkspaceFilesError = '';
  app.codingWorkspaceSettingsBusy = '';
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('coding workspace state', () => {
  it('loads the rows and the storage summary with the deleted flag', async () => {
    const fetchMock = stubFetch(workspaceRoute([workspace()]));
    await app.loadCodingWorkspaces();
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/coding/workspaces?include_deleted=false');
    expect(app.codingWorkspaces).toHaveLength(1);
    expect(app.codingWorkspacesLoaded).toBe(true);
    expect(app.codingWorkspaceStorage).toEqual(storage);
    expect(app.codingWorkspaceLiveCount).toBe(1);
    expect(app.codingWorkspaceRunningCount).toBe(0);
  });

  it('reports a load failure inline and stays unloaded', async () => {
    stubFetch(() => json({ version: 1, code: 'coding_runtime_error', message: 'The coding runtime failed.' }, 500));
    await app.loadCodingWorkspaces();
    expect(app.codingWorkspacesError).toContain('coding runtime failed');
    expect(app.codingWorkspacesLoaded).toBe(false);
    expect(app.codingWorkspacesLoading).toBe(false);
  });

  it('creates a workspace with an optional title and reloads the list', async () => {
    const created = workspace();
    const fetchMock = stubFetch((url, init) => {
      if (url === '/api/v1/coding/workspaces' && init?.method === 'POST') {
        expect(JSON.parse(init.body as string)).toEqual({ title: 'Payments prototype' });
        return json(created, 201);
      }
      return workspaceRoute([created])(url, init);
    });
    const result = await app.createCodingWorkspace('  Payments prototype  ');
    expect(result?.id).toBe('ws_1');
    expect(app.codingWorkspaceBusy).toBe('');
    expect(app.codingWorkspaces.map(item => item.id)).toEqual(['ws_1']);
    expect(toasts.items.some(item => item.message.includes('created'))).toBe(true);
    expect(fetchMock.mock.calls.filter(call => call[0] === '/api/v1/coding/workspaces').length).toBe(1);
  });

  it('surfaces runtime_not_ready from start honestly and still refreshes the row', async () => {
    const fetchMock = stubFetch((url, init) => {
      if (url === '/api/v1/coding/workspaces/ws_1/start') {
        return json({ version: 1, code: 'runtime_not_ready', message: 'runtime_not_ready' }, 409);
      }
      return workspaceRoute([workspace()])(url, init);
    });
    const started = await app.startCodingWorkspace('ws_1');
    expect(started).toBe(false);
    expect(app.codingWorkspacesError).toContain('runtime is not ready');
    expect(app.codingWorkspacesError).toContain('Settings');
    expect(app.codingWorkspaceBusy).toBe('');
    expect(app.codingWorkspaces[0].state).toBe('stopped');
    expect(fetchMock.mock.calls.some(call => String(call[0]).startsWith('/api/v1/coding/workspaces?include_deleted='))).toBe(true);
  });

  it('replaces a row after start, stop and measure', async () => {
    let row = workspace({ state: 'stopped' });
    const fetchMock = stubFetch(url => {
      if (url.endsWith('/start')) {
        row = workspace({ state: 'running' });
        return json(row);
      }
      if (url.endsWith('/stop')) {
        row = workspace({ state: 'stopped' });
        return json(row);
      }
      if (url.endsWith('/measure')) {
        row = workspace({ state: 'stopped', bytes: 9000 });
        return json(row);
      }
      if (url === '/api/v1/coding/workspaces/storage') return json(storage);
      if (url.startsWith('/api/v1/coding/workspaces?include_deleted=')) return json({ workspaces: [row] });
      return json({});
    });
    await app.startCodingWorkspace('ws_1');
    expect(app.codingWorkspaces[0].state).toBe('running');
    await app.stopCodingWorkspace('ws_1');
    expect(app.codingWorkspaces[0].state).toBe('stopped');
    await app.measureCodingWorkspace('ws_1');
    expect(app.codingWorkspaces[0].bytes).toBe(9000);
    expect(fetchMock.mock.calls.some(call => call[0] === '/api/v1/coding/workspaces/storage')).toBe(true);
  });

  it('deletes a workspace and hides it from the reloaded list', async () => {
    const fetchMock = stubFetch((url, init) => {
      if (url === '/api/v1/coding/workspaces/ws_1' && init?.method === 'DELETE') return json({ deleted: true });
      return workspaceRoute([])(url, init);
    });
    await expect(app.deleteCodingWorkspace('ws_1')).resolves.toBe(true);
    expect(fetchMock.mock.calls[0][1]?.method).toBe('DELETE');
    expect(app.codingWorkspaces).toEqual([]);
    expect(app.codingWorkspacesError).toBe('');
  });

  it('reads the probe result from the refreshed workspace row', async () => {
    stubFetch((url, init) => {
      if (url.endsWith('/probe')) {
        return json({
          ...workspace({ state: 'stopped' }),
          probe: { ok: false, verified: false, bytes: 0, duration_ms: 12 }
        });
      }
      return workspaceRoute([workspace()])(url, init);
    });
    await expect(app.probeCodingWorkspace('ws_1')).resolves.toBe(false);
    expect(toasts.items.some(item => item.message.includes('probe failed'))).toBe(true);
    expect(app.codingWorkspaces[0].state).toBe('stopped');
  });

  it('loads files for a relative path and keeps the last listing', async () => {
    const fetchMock = stubFetch((url, init) => {
      if (url.includes('/files?path=')) {
        return json({ path: 'app', entries: [{ name: 'dist', kind: 'dir', bytes: 0, modified_at_ms: null }], truncated: false });
      }
      return workspaceRoute([workspace()])(url, init);
    });
    const files = await app.loadCodingWorkspaceFiles('ws_1', 'app');
    expect(fetchMock.mock.calls[0][0]).toBe('/api/v1/coding/workspaces/ws_1/files?path=app');
    expect(files?.entries[0].name).toBe('dist');
    expect(app.codingWorkspaceFilesPath).toBe('app');
    expect(app.codingWorkspaceFilesBusy).toBe(false);
  });

  it('deletes relative paths and reports each rejected path', async () => {
    stubFetch((url, init) => {
      if (url === '/api/v1/coding/workspaces/ws_1/files' && init?.method === 'DELETE') {
        return json({ deleted: [], failed: [{ path: '../etc', code: 'invalid_workspace_path' }] });
      }
      return workspaceRoute([workspace()])(url, init);
    });
    const result = await app.deleteCodingWorkspaceFiles('ws_1', ['../etc']);
    expect(result?.failed).toEqual([{ path: '../etc', code: 'invalid_workspace_path' }]);
    expect(app.codingWorkspaceFilesError).toContain('../etc');
    expect(app.codingWorkspaceFilesError).toContain('invalid_workspace_path');
    expect(toasts.items.some(item => item.kind === 'error')).toBe(true);
  });

  it('patches the workspace limits and mirrors the server values', async () => {
    const fetchMock = stubFetch((url, init) => {
      if (url === '/api/v1/settings' && init?.method === 'PATCH') {
        return json(settings({ coding_workspace_ttl_days: 30, coding_workspace_memory_mb: 8192 }));
      }
      return workspaceRoute([])(url, init);
    });
    await expect(app.updateCodingWorkspaceSettings({
      coding_workspace_ttl_days: 30,
      coding_workspace_memory_mb: 8192
    }, 'Workspace limits saved.')).resolves.toBe(true);
    expect(JSON.parse(String(fetchMock.mock.calls[0][1]?.body))).toEqual({
      coding_workspace_ttl_days: 30,
      coding_workspace_memory_mb: 8192
    });
    expect(app.codingWorkspaceTtlDays).toBe(30);
    expect(app.codingWorkspaceMemoryMb).toBe(8192);
    expect(app.codingWorkspaceSettingsBusy).toBe('');
    expect(toasts.items.some(item => item.message === 'Workspace limits saved.')).toBe(true);
  });

  it('keeps the nested coding settings as a fallback for older payloads', () => {
    app.applyAppSettings(settings({
      coding_workspace_ttl_days: undefined,
      coding_idle_stop_minutes: undefined,
      coding: {
        enabled: true,
        runtime: {
          supported: true,
          setup_state: 'ready',
          helper_version: '0.1.0',
          containerization_commit: null,
          kernel_version: null,
          initfs_version: null,
          image_store_ok: true,
          active_helpers: 0,
          bytes: 0,
          current: '0.1.0',
          versions: ['0.1.0'],
          issues: [],
          last_error: null,
          os_version: '26.6.2'
        },
        coding_image: { reference: null, digest: null, size_bytes: 0, pinned: false },
        coding_workspace_ttl_days: 90,
        coding_idle_stop_minutes: 5
      }
    }));
    expect(app.codingWorkspaceTtlDays).toBe(90);
    expect(app.codingIdleStopMinutes).toBe(5);
  });
});
