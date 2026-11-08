import { afterEach, describe, expect, it, vi } from 'vitest';
import { app } from '../app-state.svelte';
import { sha256Hex } from '../sha256';
import { chartWidgetIdentity, isValidSpecHash, isValidWidgetId } from './snapshot';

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
});
