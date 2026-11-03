import { afterEach, describe, expect, it, vi } from 'vitest';
import { health, saveConnection } from './api';

afterEach(() => vi.unstubAllGlobals());

describe('health API', () => {
  it('returns the versioned local health response', async () => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify({ version: 1, status: 'ok' }))));
    await expect(health()).resolves.toEqual({ version: 1, status: 'ok' });
  });

  it('surfaces an HTTP failure', async () => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response('', { status: 503 })));
    await expect(health()).rejects.toThrow('503');
  });

  it('sends a backend secret reference rather than a provider key', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify({ id: 'c1', name: 'Local', base_url: 'http://127.0.0.1:1/v1', authentication_configured: true }), { status: 201 }));
    vi.stubGlobal('fetch', fetchMock);
    await saveConnection({ name: 'Local', base_url: 'http://127.0.0.1:1/v1', api_key_env: 'LOCAL_KEY' });
    const body = JSON.parse(fetchMock.mock.calls[0][1].body as string);
    expect(body.api_key_env).toBe('LOCAL_KEY');
    expect(body.api_key).toBeUndefined();
  });
});
