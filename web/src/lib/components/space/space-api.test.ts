import { afterEach, describe, expect, it, vi } from 'vitest';
import { createPage, getPage, pageListUrl } from '../../space-api';

const page = {
  id: 'page-id', parent_id: null, title: 'A page', body_md: '', revision: 1,
  created_at_ms: 1, updated_at_ms: 1, archived_at_ms: null, auto_apply: false, last_refresh_at_ms: null, path: [], assets: []
};

afterEach(() => vi.unstubAllGlobals());

describe('Space page API client', () => {
  it('sends the search query literally so % and _ are not wildcards', () => {
    const url = new URL(pageListUrl({ query: 'quarter%_report' }), 'http://127.0.0.1');
    expect(url.searchParams.get('query')).toBe('quarter%_report');
  });

  it('validates list limit and offset bounds before requesting', () => {
    expect(() => pageListUrl({ limit: 0 })).toThrow(RangeError);
    expect(() => pageListUrl({ limit: 101 })).toThrow(RangeError);
    expect(() => pageListUrl({ limit: 1.5 })).toThrow(RangeError);
    expect(() => pageListUrl({ offset: -1 })).toThrow(RangeError);
    expect(() => pageListUrl({ offset: Number.MAX_SAFE_INTEGER + 1 })).toThrow(RangeError);
  });

  it('keeps a path-like title in the JSON body, not the request path', async () => {
    let requestUrl = '';
    let requestInit: RequestInit | undefined;
    const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      requestUrl = String(input);
      requestInit = init;
      return { ok: true, status: 201, json: async () => ({ ...page, title: '../../etc/passwd' }) } as Response;
    });
    vi.stubGlobal('fetch', fetchMock);

    await createPage({ title: '../../etc/passwd' });

    expect(requestUrl).toBe('/api/v1/pages');
    expect(JSON.parse(String(requestInit?.body)).title).toBe('../../etc/passwd');
  });

  it('encodes every page id path segment', async () => {
    let requestUrl = '';
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      requestUrl = String(input);
      return { ok: true, status: 200, json: async () => page } as Response;
    });
    vi.stubGlobal('fetch', fetchMock);

    await getPage('../etc/passwd');

    expect(requestUrl).toBe('/api/v1/pages/..%2Fetc%2Fpasswd');
  });
});
