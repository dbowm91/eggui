import { afterEach, describe, expect, it, vi } from 'vitest';
import { app } from '../app-state.svelte';
import { sha256Hex } from '../sha256';
import { chartComponentIdentity, chartWidgetIdentity, isValidSpecHash, isValidWidgetId } from './snapshot';

const raw = '{"version":1,"type":"bar","title":"Revenue"}';

afterEach(() => {
  app.widgetSnapshots = {};
  vi.unstubAllGlobals();
});

describe('chart widget identity', () => {
  it('matches the Rust fence-index and spec-hash algorithm', () => {
    const first = chartWidgetIdentity(0, raw);
    expect(first.widget_id).toBe(`chart-${sha256Hex(`0:${raw}`).slice(0, 16)}`);
    expect(first.spec_sha256).toBe(sha256Hex(raw));
    const second = chartWidgetIdentity(1, raw);
    expect(second.widget_id).not.toBe(first.widget_id);
    expect(second.spec_sha256).toBe(first.spec_sha256);
    expect(isValidWidgetId(first.widget_id)).toBe(true);
    expect(isValidSpecHash(first.spec_sha256)).toBe(true);
  });

  it('recognizes malformed ids and hashes', () => {
    expect(isValidWidgetId('chart-abc')).toBe(false);
    expect(isValidWidgetId('chart-0123456789abcdef')).toBe(true);
    expect(isValidSpecHash('a'.repeat(64))).toBe(true);
    expect(isValidSpecHash('a'.repeat(63))).toBe(false);
  });
});

describe('A2UI chart component identity', () => {
  it('is stable across reloads and matches the documented hash input', () => {
    const first = chartComponentIdentity(0, 'surface-1', 'chart', raw);
    const reloaded = chartComponentIdentity(0, 'surface-1', 'chart', raw);
    expect(reloaded).toEqual(first);
    expect(first.widget_id).toBe(`chart-${sha256Hex('ui:0:surface-1:chart').slice(0, 16)}`);
    expect(first.spec_sha256).toBe(sha256Hex(raw));
    expect(isValidWidgetId(first.widget_id)).toBe(true);
    expect(isValidSpecHash(first.spec_sha256)).toBe(true);
  });

  it('does not collide with a chart fence at the same index', () => {
    const ui = chartComponentIdentity(0, 'surface-1', 'chart', raw);
    const fence = chartWidgetIdentity(0, raw);
    expect(ui.spec_sha256).toBe(fence.spec_sha256);
    expect(ui.widget_id).not.toBe(fence.widget_id);
    // Different surfaces or component ids in the same fence are distinct too.
    expect(chartComponentIdentity(0, 'surface-2', 'chart', raw).widget_id).not.toBe(ui.widget_id);
    expect(chartComponentIdentity(0, 'surface-1', 'other', raw).widget_id).not.toBe(ui.widget_id);
  });

  it('produces a new widget id when the component id changes and a new hash when the props change', () => {
    const first = chartComponentIdentity(1, 'surface-1', 'chart', raw);
    const renamed = chartComponentIdentity(1, 'surface-1', 'chart-2', raw);
    const changedProps = JSON.stringify({ ...JSON.parse(raw), title: 'Costs by month' });
    const changed = chartComponentIdentity(1, 'surface-1', 'chart', changedProps);
    expect(renamed.widget_id).not.toBe(first.widget_id);
    expect(renamed.spec_sha256).toBe(first.spec_sha256);
    expect(changed.widget_id).toBe(first.widget_id);
    expect(changed.spec_sha256).not.toBe(first.spec_sha256);
  });
});

describe('snapshot store', () => {
  const input = {
    widget_id: chartWidgetIdentity(0, raw).widget_id,
    spec_sha256: chartWidgetIdentity(0, raw).spec_sha256,
    columns: ['region', 'revenue'],
    rows: [{ region: 'East', revenue: 10 }],
    row_count: 1,
    truncated: false
  };

  it('ignores a snapshot with a stale spec hash', () => {
    app.widgetSnapshots = {
      [`stale-message:${input.widget_id}`]: {
        ...input,
        message_id: 'stale-message',
        computed_at_ms: 1
      }
    };
    expect(app.widgetSnapshot('stale-message', input.widget_id, 'b'.repeat(64))).toBeNull();
    expect(app.widgetSnapshot('stale-message', input.widget_id, input.spec_sha256)).not.toBeNull();
  });

  it('writes a snapshot once and keeps the local copy', async () => {
    const fetchSpy = vi.fn().mockResolvedValue({ status: 204, ok: true } as Response);
    vi.stubGlobal('fetch', fetchSpy);
    await app.writeWidgetSnapshot('dedupe-message', input);
    await app.writeWidgetSnapshot('dedupe-message', input);
    expect(fetchSpy).toHaveBeenCalledTimes(1);
    expect(app.widgetSnapshot('dedupe-message', input.widget_id, input.spec_sha256)).not.toBeNull();
  });

  function httpError(status: number): Response {
    return {
      status,
      ok: false,
      json: async () => ({ version: 1, code: 'invalid_widget_snapshot', message: 'Nope.' })
    } as Response;
  }

  const retryInput = {
    ...input,
    columns: ['private_column'],
    rows: [{ private_column: 'TOP_SECRET_CELL' }]
  };

  it('retries a 500 with the documented backoff and then succeeds', async () => {
    const fetchSpy = vi.fn()
      .mockResolvedValueOnce(httpError(500))
      .mockResolvedValueOnce({ status: 204, ok: true } as Response);
    vi.stubGlobal('fetch', fetchSpy);
    const sleep = vi.fn().mockResolvedValue(undefined);
    await app.writeWidgetSnapshot('retry-500-message', retryInput, {
      delays: [500, 1_500, 4_000],
      sleep
    });
    expect(fetchSpy).toHaveBeenCalledTimes(2);
    expect(sleep.mock.calls).toEqual([[500]]);
    expect(app.widgetSnapshot('retry-500-message', retryInput.widget_id, retryInput.spec_sha256)).not.toBeNull();
  });

  it('retries a network failure but not a 400 or 404', async () => {
    const network = vi.fn()
      .mockRejectedValueOnce(new TypeError('Failed to fetch'))
      .mockResolvedValueOnce({ status: 204, ok: true } as Response);
    vi.stubGlobal('fetch', network);
    const sleep = vi.fn().mockResolvedValue(undefined);
    await app.writeWidgetSnapshot('retry-network-message', retryInput, { sleep });
    expect(network).toHaveBeenCalledTimes(2);
    expect(sleep).toHaveBeenCalledWith(500);

    for (const status of [400, 404]) {
      const fetchSpy = vi.fn().mockResolvedValue(httpError(status));
      vi.stubGlobal('fetch', fetchSpy);
      await app.writeWidgetSnapshot(`no-retry-${status}-message`, retryInput, { sleep });
      expect(fetchSpy).toHaveBeenCalledTimes(1);
      expect(app.widgetSnapshot(`no-retry-${status}-message`, retryInput.widget_id, retryInput.spec_sha256)).toBeNull();
    }
  });

  it('cools down after a final failure and lets a later mount retry', async () => {
    const fetchSpy = vi.fn()
      .mockResolvedValueOnce(httpError(500))
      .mockResolvedValueOnce(httpError(500))
      .mockResolvedValueOnce(httpError(500))
      .mockResolvedValueOnce(httpError(500))
      .mockResolvedValueOnce({ status: 204, ok: true } as Response);
    vi.stubGlobal('fetch', fetchSpy);
    const sleep = vi.fn().mockResolvedValue(undefined);
    await app.writeWidgetSnapshot('retry-exhausted-message', retryInput, { sleep });
    expect(fetchSpy).toHaveBeenCalledTimes(4);
    expect(sleep.mock.calls).toEqual([[500], [1_500], [4_000]]);
    expect(app.widgetSnapshot('retry-exhausted-message', retryInput.widget_id, retryInput.spec_sha256)).toBeNull();

    await app.writeWidgetSnapshot('retry-exhausted-message', retryInput, { sleep });
    expect(fetchSpy).toHaveBeenCalledTimes(5);
    expect(app.widgetSnapshot('retry-exhausted-message', retryInput.widget_id, retryInput.spec_sha256)).not.toBeNull();
  });

  it('logs one bounded status line and never logs rows or columns', async () => {
    const debug = vi.spyOn(console, 'debug').mockImplementation(() => {});
    const fetchSpy = vi.fn()
      .mockResolvedValueOnce(httpError(500))
      .mockResolvedValueOnce(httpError(500))
      .mockResolvedValueOnce(httpError(500))
      .mockResolvedValueOnce(httpError(500));
    vi.stubGlobal('fetch', fetchSpy);
    const sleep = vi.fn().mockResolvedValue(undefined);
    await app.writeWidgetSnapshot('retry-log-message', retryInput, { sleep });
    expect(debug).toHaveBeenCalledTimes(1);
    const logged = JSON.stringify(debug.mock.calls[0]);
    expect(logged).toContain('retry-log-message');
    expect(logged).toContain(retryInput.widget_id);
    expect(logged).toContain('http_5xx');
    expect(logged).not.toContain('private_column');
    expect(logged).not.toContain('TOP_SECRET_CELL');
    debug.mockRestore();
  });
});
