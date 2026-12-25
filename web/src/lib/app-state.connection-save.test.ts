import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('./api', async importOriginal => {
  const actual = await importOriginal<typeof import('./api')>();
  return {
    ...actual,
    connections: vi.fn(),
    saveConnection: vi.fn()
  };
});

import * as api from './api';
import { app } from './app-state.svelte';
import type { Connection } from './api';

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => { resolve = res; reject = rej; });
  return { promise, resolve, reject };
}

const submitEvent = () => ({ preventDefault: vi.fn() } as unknown as SubmitEvent);

const savedConnection = (): Connection => ({
  id: 'conn-1',
  name: 'Local',
  base_url: 'http://127.0.0.1:11434/v1',
  models_url: null,
  authentication_configured: false,
  send_opencode_session: false
});

beforeEach(() => {
  vi.mocked(api.connections).mockReset();
  vi.mocked(api.saveConnection).mockReset();
  vi.mocked(api.connections).mockResolvedValue([]);
  app.connectionEditorOpen = false;
  app.connectionEditorId = '';
  app.connectionSaving = false;
  app.connectionError = '';
  app.connectionForm = {
    name: '',
    base_url: '',
    models_url: '',
    api_key_env: '',
    api_key: '',
    clear_credentials: false,
    send_opencode_session: false
  };
});

describe('connection editor save latch', () => {
  it('ignores a second submit while the first save is in flight', async () => {
    const pending = deferred<Connection>();
    vi.mocked(api.saveConnection).mockReturnValue(pending.promise);
    app.openConnectionEditor();
    app.connectionForm.name = 'Local';
    app.connectionForm.base_url = 'http://127.0.0.1:11434/v1';

    const first = app.saveConnection(submitEvent());
    const second = app.saveConnection(submitEvent());

    expect(api.saveConnection).toHaveBeenCalledTimes(1);
    expect(app.connectionSaving).toBe(true);

    pending.resolve(savedConnection());
    await Promise.all([first, second]);

    expect(app.connectionSaving).toBe(false);
    expect(app.connectionEditorOpen).toBe(false);
    expect(api.connections).toHaveBeenCalledTimes(1);
  });

  it('releases the latch after a failed save and keeps the editor open', async () => {
    const pending = deferred<Connection>();
    vi.mocked(api.saveConnection).mockReturnValue(pending.promise);
    app.openConnectionEditor();
    app.connectionForm.name = 'Local';
    app.connectionForm.base_url = 'http://127.0.0.1:11434/v1';

    const first = app.saveConnection(submitEvent());
    const second = app.saveConnection(submitEvent());
    expect(api.saveConnection).toHaveBeenCalledTimes(1);

    pending.reject(new Error('boom'));
    await Promise.all([first, second]);

    expect(app.connectionSaving).toBe(false);
    expect(app.connectionEditorOpen).toBe(true);
    expect(app.connectionError).not.toBe('');
  });
});
