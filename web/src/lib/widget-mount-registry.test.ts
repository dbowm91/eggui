import { describe, expect, it, vi } from 'vitest';
import { MAX_MOUNTED_WIDGETS, WidgetMountRegistry } from './widget-mount-registry';

function clock(start = 1000) {
  let value = start;
  return {
    now: () => value,
    advance: (ms = 1) => {
      value += ms;
      return value;
    }
  };
}

describe('WidgetMountRegistry', () => {
  it('caps mounted widgets and evicts the least recently visible off-screen one', () => {
    const time = clock();
    const registry = new WidgetMountRegistry(3, time.now);
    const evicted: string[] = [];
    const acquire = (id: string) => {
      registry.acquire(id, () => evicted.push(id));
      registry.setIntersecting(id, false);
      time.advance();
    };

    acquire('a');
    acquire('b');
    acquire('c');
    expect(registry.size).toBe(3);
    expect(evicted).toEqual([]);

    // Refresh `a` so `b` becomes the least recently visible.
    registry.setIntersecting('a', true);
    time.advance();
    registry.setIntersecting('a', false);
    time.advance();

    registry.acquire('d', () => evicted.push('d'));
    expect(registry.size).toBe(3);
    expect(evicted).toEqual(['b']);
    expect(registry.has('a')).toBe(true);
    expect(registry.has('b')).toBe(false);
    expect(registry.has('d')).toBe(true);
  });

  it('never evicts a widget that intersects the viewport', () => {
    const registry = new WidgetMountRegistry(2);
    const evicted: string[] = [];
    registry.acquire('a', () => evicted.push('a'));
    registry.acquire('b', () => evicted.push('b'));
    registry.setIntersecting('a', true);
    registry.setIntersecting('b', true);

    registry.acquire('c', () => evicted.push('c'));
    // Both existing widgets are visible; the cap is exceeded rather than
    // pulling an iframe out from under the owner.
    expect(registry.size).toBe(3);
    expect(evicted).toEqual([]);
  });

  it('evicts only off-screen widgets, oldest first', () => {
    const time = clock();
    const registry = new WidgetMountRegistry(2, time.now);
    const evicted: string[] = [];
    registry.acquire('old-visible', () => evicted.push('old-visible'));
    time.advance();
    registry.acquire('old-hidden', () => evicted.push('old-hidden'));
    registry.setIntersecting('old-hidden', false);
    time.advance();

    registry.acquire('new', () => evicted.push('new'));
    expect(evicted).toEqual(['old-hidden']);
    expect(registry.has('old-visible')).toBe(true);
    expect(registry.has('new')).toBe(true);
  });

  it('releasing a widget frees its slot and forgets its eviction', () => {
    const registry = new WidgetMountRegistry(1);
    const evicted: string[] = [];
    registry.acquire('a', () => evicted.push('a'));
    registry.setIntersecting('a', false);
    registry.acquire('b', () => evicted.push('b'));
    expect(evicted).toEqual(['a']);
    expect(registry.isEvicted('a')).toBe(true);

    registry.release('a');
    expect(registry.isEvicted('a')).toBe(false);
    registry.release('b');
    expect(registry.size).toBe(0);
  });

  it('uses the shared cap of 24 in the default registry', () => {
    expect(MAX_MOUNTED_WIDGETS).toBe(24);
    const registry = new WidgetMountRegistry();
    const evict = vi.fn();
    for (let index = 0; index < MAX_MOUNTED_WIDGETS; index += 1) {
      registry.acquire(`w${index}`, evict);
      registry.setIntersecting(`w${index}`, false);
    }
    registry.acquire('overflow', evict);
    expect(registry.size).toBe(MAX_MOUNTED_WIDGETS);
    expect(evict).toHaveBeenCalledTimes(1);
  });
});
