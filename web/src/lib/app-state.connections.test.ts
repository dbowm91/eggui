import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('./api', async importOriginal => {
  const actual = await importOriginal<typeof import('./api')>();
  return {
    ...actual,
    checkConnection: vi.fn(),
    models: vi.fn(),
    deleteConnection: vi.fn()
  };
});

import * as api from './api';
import { app } from './app-state.svelte';
import { confirmDialog } from './confirm.svelte';
import { toasts } from './toasts.svelte';
import type { Connection, Model } from './api';

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => { resolve = res; reject = rej; });
  return { promise, resolve, reject };
}

const connection: Connection = {
  id: 'conn-1',
  name: 'Mock provider',
  base_url: 'http://127.0.0.1:9/v1',
  models_url: null,
  authentication_configured: false,
  send_opencode_session: false
};

const model: Model = { id: 'model', owned_by: null };

beforeEach(() => {
  vi.mocked(api.checkConnection).mockReset();
  vi.mocked(api.models).mockReset();
  vi.mocked(api.deleteConnection).mockReset();
  app.connections = [connection];
  app.modelsByConnection = {};
  app.selectedConnectionId = '';
  app.selectedModelId = '';
  app.checkingId = '';
  app.defaultModel = '';
  app.runError = '';
  toasts.clear();
  localStorage.clear();
});

afterEach(() => {
  confirmDialog.cancel();
  vi.restoreAllMocks();
  toasts.clear();
  app.connections = [];
  app.modelsByConnection = {};
  app.checkingId = '';
  app.selectedConnectionId = '';
  app.selectedModelId = '';
  localStorage.clear();
});

describe('connection discovery races (C5-W4)', () => {
  it('discards a late model list for a connection removed while discovery was in flight', async () => {
    const pending = deferred<Model[]>();
    vi.mocked(api.models).mockReturnValue(pending.promise);
    vi.mocked(api.deleteConnection).mockResolvedValue();
    vi.spyOn(confirmDialog, 'ask').mockResolvedValue(true);
    app.selectedConnectionId = 'conn-1';
    app.selectedModelId = '';
    localStorage.setItem('eggui.models.conn-1', '[]');

    const loading = app.loadModels('conn-1');
    expect(app.checkingId).toBe('conn-1');
    await app.removeConnection(connection);
    expect(app.connections).toEqual([]);
    expect(app.selectedConnectionId).toBe('');
    toasts.clear();

    pending.resolve([model]);
    await loading;
    expect(app.modelsByConnection['conn-1']).toBeUndefined();
    expect(localStorage.getItem('eggui.models.conn-1')).toBeNull();
    expect(app.selectedModelId).toBe('');
    expect(app.checkingId).toBe('');
    expect(toasts.items).toEqual([]);
  });

  it('discards a late discovery failure for a removed connection', async () => {
    const pending = deferred<Model[]>();
    vi.mocked(api.models).mockReturnValue(pending.promise);
    vi.mocked(api.deleteConnection).mockResolvedValue();
    vi.spyOn(confirmDialog, 'ask').mockResolvedValue(true);

    const loading = app.loadModels('conn-1');
    await app.removeConnection(connection);
    toasts.clear();

    pending.reject(new Error('Discovery failed.'));
    await loading;
    expect(app.modelsByConnection['conn-1']).toBeUndefined();
    expect(toasts.items).toEqual([]);
    expect(app.checkingId).toBe('');
  });

  it('discards a late test result and toast for a removed connection', async () => {
    const check = deferred<{ connected: boolean; model_count: number }>();
    vi.mocked(api.checkConnection).mockReturnValue(check.promise);
    vi.mocked(api.models).mockResolvedValue([model]);
    vi.mocked(api.deleteConnection).mockResolvedValue();
    vi.spyOn(confirmDialog, 'ask').mockResolvedValue(true);
    app.selectedConnectionId = 'other-conn';
    app.selectedModelId = 'other-model';

    const testing = app.testConnection(connection);
    expect(app.checkingId).toBe('conn-1');
    await app.removeConnection(connection);
    toasts.clear();

    check.resolve({ connected: true, model_count: 1 });
    await testing;
    expect(app.modelsByConnection['conn-1']).toBeUndefined();
    expect(localStorage.getItem('eggui.models.conn-1')).toBeNull();
    expect(app.selectedConnectionId).toBe('other-conn');
    expect(app.selectedModelId).toBe('other-model');
    expect(app.checkingId).toBe('');
    expect(toasts.items).toEqual([]);
  });

  it('discards a late test failure for a removed connection', async () => {
    const check = deferred<{ connected: boolean; model_count: number }>();
    vi.mocked(api.checkConnection).mockReturnValue(check.promise);
    vi.mocked(api.deleteConnection).mockResolvedValue();
    vi.spyOn(confirmDialog, 'ask').mockResolvedValue(true);

    const testing = app.testConnection(connection);
    await app.removeConnection(connection);
    toasts.clear();

    check.reject(new Error('Connection check failed.'));
    await testing;
    expect(app.modelsByConnection['conn-1']).toBeUndefined();
    expect(toasts.items).toEqual([]);
    expect(app.checkingId).toBe('');
  });

  it('still caches and selects models for a connection that remains present', async () => {
    vi.mocked(api.models).mockResolvedValue([model]);
    app.selectedConnectionId = 'conn-1';
    app.selectedModelId = '';

    await app.loadModels('conn-1');
    expect(app.modelsByConnection['conn-1']).toEqual([model]);
    expect(JSON.parse(localStorage.getItem('eggui.models.conn-1') ?? '[]')).toEqual([model]);
    expect(app.selectedModelId).toBe('model');

    vi.mocked(api.checkConnection).mockResolvedValue({ connected: true, model_count: 1 });
    toasts.clear();
    await app.testConnection(connection);
    expect(app.modelsByConnection['conn-1']).toEqual([model]);
    expect(toasts.items.map(item => item.message)).toContain('Connected. 1 model found.');
    expect(app.checkingId).toBe('');
  });
});
