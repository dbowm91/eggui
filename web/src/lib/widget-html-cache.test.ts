import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  WIDGET_HTML_CACHE_MAX,
  WIDGET_HTML_CACHE_TTL_MS,
  clearWidgetHtmlCache,
  getCachedWidgetHtml,
  loadWidgetHtml,
  setCachedWidgetHtml,
  widgetHtmlCacheSize
} from './widget-html-cache';

afterEach(() => {
  clearWidgetHtmlCache();
  vi.restoreAllMocks();
});

describe('widget HTML cache', () => {
  it('serves from memory within the TTL and refetches after it', async () => {
    const now = vi.spyOn(Date, 'now').mockReturnValue(1_000);
    setCachedWidgetHtml('fixture', 'weather', '<html>old</html>', 1_000);

    now.mockReturnValue(1_000 + WIDGET_HTML_CACHE_TTL_MS);
    const loader = vi.fn(async () => '<html>fresh</html>');
    await expect(
      loadWidgetHtml('fixture', 'weather', loader, new AbortController().signal)
    ).resolves.toBe('<html>old</html>');
    expect(loader).not.toHaveBeenCalled();

    now.mockReturnValue(1_000 + WIDGET_HTML_CACHE_TTL_MS + 1);
    await expect(
      loadWidgetHtml('fixture', 'weather', loader, new AbortController().signal)
    ).resolves.toBe('<html>fresh</html>');
    expect(loader).toHaveBeenCalledTimes(1);
    expect(getCachedWidgetHtml('fixture', 'weather')).toBe('<html>fresh</html>');
  });

  it('shares one in-flight request between concurrent widgets', async () => {
    const loader = vi.fn(async () => '<html>shared</html>');
    const controllerA = new AbortController();
    const controllerB = new AbortController();

    const [a, b] = await Promise.all([
      loadWidgetHtml('fixture', 'weather', loader, controllerA.signal),
      loadWidgetHtml('fixture', 'weather', loader, controllerB.signal)
    ]);

    expect(a).toBe('<html>shared</html>');
    expect(b).toBe('<html>shared</html>');
    expect(loader).toHaveBeenCalledTimes(1);
    expect(getCachedWidgetHtml('fixture', 'weather')).toBe('<html>shared</html>');
  });

  it('does not cache a failed fetch and retries it on the next load', async () => {
    const loader = vi
      .fn()
      .mockRejectedValueOnce(new Error('plugin down'))
      .mockResolvedValueOnce('<html>recovered</html>');

    await expect(
      loadWidgetHtml('fixture', 'weather', loader, new AbortController().signal)
    ).rejects.toThrow('plugin down');
    expect(getCachedWidgetHtml('fixture', 'weather')).toBeNull();

    await expect(
      loadWidgetHtml('fixture', 'weather', loader, new AbortController().signal)
    ).resolves.toBe('<html>recovered</html>');
    expect(loader).toHaveBeenCalledTimes(2);
  });

  it('keeps the cache bounded with a least-recently-used eviction', () => {
    for (let index = 0; index < WIDGET_HTML_CACHE_MAX; index += 1) {
      setCachedWidgetHtml('fixture', `r${index}`, '<html>', 1_000 + index);
    }
    expect(widgetHtmlCacheSize()).toBe(WIDGET_HTML_CACHE_MAX);
    // Refresh r0, then insert one more: r1 is the least recently used.
    expect(getCachedWidgetHtml('fixture', 'r0', 2_000)).toBe('<html>');
    setCachedWidgetHtml('fixture', 'extra', '<html>', 2_001);
    expect(widgetHtmlCacheSize()).toBe(WIDGET_HTML_CACHE_MAX);
    expect(getCachedWidgetHtml('fixture', 'r1', 2_100)).toBeNull();
    expect(getCachedWidgetHtml('fixture', 'r0', 2_100)).toBe('<html>');
  });

  it('clearWidgetHtmlCache drops entries and in-flight requests', async () => {
    const deferred: { reject?: (error: Error) => void } = {};
    const loader = vi.fn(() => new Promise<string>((_resolve, failed) => {
      deferred.reject = failed;
    }));
    const pending = loadWidgetHtml('fixture', 'weather', loader, new AbortController().signal);
    clearWidgetHtmlCache();
    deferred.reject?.(new DOMException('aborted', 'AbortError'));
    await expect(pending).rejects.toThrow();
    expect(widgetHtmlCacheSize()).toBe(0);
    await expect(
      loadWidgetHtml('fixture', 'weather', async () => '<html>fresh</html>', new AbortController().signal)
    ).resolves.toBe('<html>fresh</html>');
  });
});
