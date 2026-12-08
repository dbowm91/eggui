import { afterEach, describe, expect, it, vi } from 'vitest';
import { adminRequest } from './admin-api';

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('adminRequest', () => {
  it('returns undefined for a successful 204 response', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal('fetch', fetchMock);

    await expect(adminRequest<void>('/api/v1/admin/providers/grants/grant-1', { method: 'DELETE' }))
      .resolves.toBeUndefined();
  });

  it('parses JSON bodies for other successful responses', async () => {
    const payload = { id: 'provider-1', enabled: true };
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify(payload), { status: 200 }));
    vi.stubGlobal('fetch', fetchMock);

    await expect(adminRequest<typeof payload>('/api/v1/admin/providers/provider-1'))
      .resolves.toEqual(payload);
  });
});
