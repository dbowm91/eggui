/**
 * One shared in-memory cache for plugin widget HTML in this tab.
 *
 * Before the shared cache each `PluginWidget` instance owned a private `Map`, so two
 * widgets from the same plugin fetched the same `ui://` resource twice. The
 * cache is keyed by `pluginId:resourceId`, bounded to 16 entries, and trusts an
 * entry for ten minutes. It is never persisted and never exported.
 *
 * Concurrent loads share one in-flight request, so two widgets mounted in the
 * same tick still issue one fetch. Aborting every waiter aborts the request;
 * aborting one waiter leaves the others in place.
 *
 * A failed fetch is never stored: the entry is only written on success.
 */

export const WIDGET_HTML_CACHE_TTL_MS = 10 * 60 * 1000;
export const WIDGET_HTML_CACHE_MAX = 16;

type WidgetHtmlEntry = {
  html: string;
  cachedAt: number;
  lastUsedAt: number;
};

type InflightRequest = {
  promise: Promise<string>;
  controller: AbortController;
  waiters: number;
};

const cache = new Map<string, WidgetHtmlEntry>();
const inflight = new Map<string, InflightRequest>();

export function widgetHtmlCacheKey(pluginId: string, resourceId: string): string {
  return `${pluginId}:${resourceId}`;
}

/** Returns fresh HTML or null. An expired entry is dropped and reported as a miss. */
export function getCachedWidgetHtml(
  pluginId: string,
  resourceId: string,
  now: number = Date.now()
): string | null {
  const key = widgetHtmlCacheKey(pluginId, resourceId);
  const entry = cache.get(key);
  if (!entry) return null;
  if (now - entry.cachedAt > WIDGET_HTML_CACHE_TTL_MS) {
    cache.delete(key);
    return null;
  }
  entry.lastUsedAt = now;
  return entry.html;
}

/** Store one successful response, evicting the least recently used entry. */
export function setCachedWidgetHtml(
  pluginId: string,
  resourceId: string,
  html: string,
  now: number = Date.now()
): void {
  const key = widgetHtmlCacheKey(pluginId, resourceId);
  if (!cache.has(key) && cache.size >= WIDGET_HTML_CACHE_MAX) {
    let oldestKey: string | null = null;
    let oldestUsed = Number.POSITIVE_INFINITY;
    for (const [candidate, entry] of cache) {
      if (entry.lastUsedAt < oldestUsed) {
        oldestUsed = entry.lastUsedAt;
        oldestKey = candidate;
      }
    }
    if (oldestKey !== null) cache.delete(oldestKey);
  }
  cache.set(key, { html, cachedAt: now, lastUsedAt: now });
}

/**
 * Return cached HTML or run one shared fetch. `loader` receives the shared
 * abort signal, so the existing abort path still cancels the request when no
 * waiter remains. A rejected loader is never cached.
 */
export function loadWidgetHtml(
  pluginId: string,
  resourceId: string,
  loader: (signal: AbortSignal) => Promise<string>,
  signal: AbortSignal
): Promise<string> {
  const cached = getCachedWidgetHtml(pluginId, resourceId);
  if (cached !== null) return Promise.resolve(cached);

  const key = widgetHtmlCacheKey(pluginId, resourceId);
  let request = inflight.get(key);
  if (!request) {
    const controller = new AbortController();
    const promise = loader(controller.signal).then(
      html => {
        setCachedWidgetHtml(pluginId, resourceId, html);
        inflight.delete(key);
        return html;
      },
      error => {
        inflight.delete(key);
        throw error;
      }
    );
    request = { promise, controller, waiters: 0 };
    inflight.set(key, request);
  }
  request.waiters += 1;
  const shared = request;

  return new Promise<string>((resolve, reject) => {
    const detach = () => signal.removeEventListener('abort', onAbort);
    const onAbort = () => {
      detach();
      shared.waiters -= 1;
      if (shared.waiters <= 0) {
        shared.controller.abort();
        if (inflight.get(key) === shared) inflight.delete(key);
      }
      reject(new DOMException('The plugin widget request was aborted.', 'AbortError'));
    };
    if (signal.aborted) {
      onAbort();
      return;
    }
    signal.addEventListener('abort', onAbort, { once: true });
    shared.promise.then(
      html => {
        detach();
        resolve(html);
      },
      error => {
        detach();
        reject(error);
      }
    );
  });
}

/** Test seam: drop every entry and in-flight request between cases. */
export function clearWidgetHtmlCache(): void {
  for (const request of inflight.values()) request.controller.abort();
  inflight.clear();
  cache.clear();
}

/** Test seam: current bounded size. */
export function widgetHtmlCacheSize(): number {
  return cache.size;
}
