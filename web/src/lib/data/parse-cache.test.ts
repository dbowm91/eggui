import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { webcrypto } from 'node:crypto';
import { createParseCache, PARSE_CACHE_BYTES, PARSE_CACHE_ENTRIES } from './parse-cache';
import { parseDataQuery, runDataQuery } from './transform';

beforeEach(() => {
  // jsdom does not ship SubtleCrypto; the worker does.
  vi.stubGlobal('crypto', webcrypto);
});

afterEach(() => {
  vi.unstubAllGlobals();
});

const csv = 'region,revenue\nEast,10\nWest,20\n';

function bytes(text: string): ArrayBuffer {
  return new TextEncoder().encode(text).buffer as ArrayBuffer;
}

const sumQuery = parseDataQuery({
  version: 1,
  source: { attachment_id: 'attachment_1' },
  group_by: ['region'],
  aggregate: [{ column: 'revenue', op: 'sum', as: 'revenue' }]
});

const countQuery = parseDataQuery({
  version: 1,
  source: { attachment_id: 'attachment_1' },
  group_by: ['region'],
  aggregate: [{ column: 'revenue', op: 'count', as: 'rows' }]
});

describe('worker parse cache', () => {
  it('parses once and serves the second request from the cache', async () => {
    const cache = createParseCache();
    const first = await cache.load(bytes(csv), 'csv');
    const second = await cache.load(bytes(csv), 'csv');

    expect(first.hit).toBe(false);
    expect(second.hit).toBe(true);
    expect(second.table.columns).toEqual(['region', 'revenue']);
    expect(second.table.rows[0].region).toBe('East');
    expect(cache.stats()).toMatchObject({ parses: 1, hits: 1, entries: 1 });
  });

  it('misses when the bytes or the format change', async () => {
    const cache = createParseCache();
    await cache.load(bytes(csv), 'csv');
    await cache.load(bytes('region,revenue\nNorth,30\n'), 'csv');
    await cache.load(bytes(csv), 'tsv');
    expect(cache.stats().parses).toBe(3);
    expect(cache.stats().hits).toBe(0);
  });

  it('shares one parse for two different transforms over the same CSV', async () => {
    const cache = createParseCache();
    const { table } = await cache.load(bytes(csv), 'csv');
    const sums = runDataQuery(table, sumQuery);
    const counts = runDataQuery(table, countQuery);

    expect(cache.stats().parses).toBe(1);
    expect(sums.rows).toEqual([
      { region: 'East', revenue: 10 },
      { region: 'West', revenue: 20 }
    ]);
    expect(counts.rows).toEqual([
      { region: 'East', rows: 1 },
      { region: 'West', rows: 1 }
    ]);
    // The transforms never mutate the retained table.
    expect(runDataQuery(table, sumQuery).rows).toEqual(sums.rows);
    expect(cache.stats().hits).toBe(0);
  });

  it('keeps at most three tables and evicts the oldest before a fourth parse', async () => {
    const cache = createParseCache();
    for (const text of ['a,b\n1,2', 'a,b\n3,4', 'a,b\n5,6']) {
      await cache.load(bytes(text), 'csv');
    }
    const fourth = await cache.load(bytes('a,b\n7,8'), 'csv');
    expect(fourth.hit).toBe(false);
    expect(cache.stats().entries).toBe(PARSE_CACHE_ENTRIES);
    expect(cache.stats().parses).toBe(4);

    const recent = await cache.load(bytes('a,b\n7,8'), 'csv');
    expect(recent.hit).toBe(true);
    expect(cache.stats().parses).toBe(4);

    const evicted = await cache.load(bytes('a,b\n1,2'), 'csv');
    expect(evicted.hit).toBe(false);
    expect(cache.stats().parses).toBe(5);
  });

  it('evicts to stay inside the byte budget', async () => {
    const cache = createParseCache({ maxEntries: 10, maxBytes: 16 });
    await cache.load(bytes('a,b\n1,2'), 'csv');
    await cache.load(bytes('a,b\n3,4'), 'csv');
    expect(cache.stats()).toMatchObject({ entries: 2, parses: 2, bytes: 14 });

    // 14 + 7 > 16, so the oldest table is dropped before this one is parsed.
    await cache.load(bytes('a,b\n5,6'), 'csv');
    expect(cache.stats()).toMatchObject({ entries: 2, parses: 3, bytes: 14 });

    const evicted = await cache.load(bytes('a,b\n1,2'), 'csv');
    expect(evicted.hit).toBe(false);
    expect(cache.stats().parses).toBe(4);
  });

  it('parses but does not retain an input larger than the whole budget', async () => {
    const cache = createParseCache({ maxBytes: 4 });
    const first = await cache.load(bytes(csv), 'csv');
    const second = await cache.load(bytes(csv), 'csv');
    expect(first.hit).toBe(false);
    expect(second.hit).toBe(false);
    expect(cache.stats()).toMatchObject({ parses: 2, hits: 0, entries: 0 });
  });

  it('defaults to a three entry, 8 MiB budget', () => {
    expect(PARSE_CACHE_ENTRIES).toBe(3);
    expect(PARSE_CACHE_BYTES).toBe(8 * 1024 * 1024);
    expect(createParseCache().stats()).toEqual({ parses: 0, hits: 0, entries: 0, bytes: 0 });
  });
});
