import { parseTabularBytes, type DataFormat, type ParsedTable } from './transform';

/** Parsed tables retained by the worker; the oldest is evicted first. */
export const PARSE_CACHE_ENTRIES = 3;
/**
 * Estimated retention budget. The estimate is the input byte length because
 * the parsed rows are proportional to it, and the attachment cap keeps one
 * table well under this value.
 */
export const PARSE_CACHE_BYTES = 8 * 1024 * 1024;

type CacheEntry = {
  key: string;
  estimatedBytes: number;
  table: ParsedTable;
};

export type ParseCacheStats = {
  /** Tables parsed from bytes (a cache miss). */
  parses: number;
  /** Requests served from a retained table. */
  hits: number;
  /** Retained tables. */
  entries: number;
  /** Estimated retained bytes. */
  bytes: number;
};

export type ParseCacheHit = {
  table: ParsedTable;
  hit: boolean;
};

export type ParseCache = {
  load(bytes: ArrayBuffer, format: DataFormat): Promise<ParseCacheHit>;
  stats(): ParseCacheStats;
  clear(): void;
};

async function digestHex(bytes: ArrayBuffer): Promise<string> {
  const digest = await globalThis.crypto.subtle.digest('SHA-256', bytes);
  return Array.from(new Uint8Array(digest), byte => byte.toString(16).padStart(2, '0')).join('');
}

/**
 * LRU of parsed tables keyed by content hash plus format, so two charts over
 * the same attachment share one parse while a changed attachment or format
 * misses. Only the parsed table is shared; the transform always reruns.
 */
export function createParseCache(options: {
  maxEntries?: number;
  maxBytes?: number;
} = {}): ParseCache {
  const maxEntries = options.maxEntries ?? PARSE_CACHE_ENTRIES;
  const maxBytes = options.maxBytes ?? PARSE_CACHE_BYTES;
  // Most recently used first.
  const entries: CacheEntry[] = [];
  let parses = 0;
  let hits = 0;

  function retainedBytes(): number {
    return entries.reduce((total, entry) => total + entry.estimatedBytes, 0);
  }

  function evictFor(estimatedBytes: number): void {
    // A table larger than the whole budget is never retained and never evicts
    // the tables that fit.
    if (estimatedBytes > maxBytes) return;
    while (entries.length && (entries.length >= maxEntries || retainedBytes() + estimatedBytes > maxBytes)) {
      entries.pop();
    }
  }

  return {
    async load(bytes: ArrayBuffer, format: DataFormat): Promise<ParseCacheHit> {
      const key = `${format}:${await digestHex(bytes)}`;
      const index = entries.findIndex(entry => entry.key === key);
      if (index >= 0) {
        const entry = entries.splice(index, 1)[0];
        entries.unshift(entry);
        hits += 1;
        return { table: entry.table, hit: true };
      }

      const estimatedBytes = bytes.byteLength;
      // Evict before parsing so the peak is bounded even if parsing throws.
      evictFor(estimatedBytes);
      const table = parseTabularBytes(bytes, format);
      parses += 1;
      if (estimatedBytes <= maxBytes) {
        entries.unshift({ key, estimatedBytes, table });
      }
      return { table, hit: false };
    },

    stats(): ParseCacheStats {
      return { parses, hits, entries: entries.length, bytes: retainedBytes() };
    },

    clear(): void {
      entries.length = 0;
    }
  };
}
