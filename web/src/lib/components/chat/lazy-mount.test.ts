import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render } from '@testing-library/svelte';
import { createRawSnippet, tick } from 'svelte';
import LazyMount from './LazyMount.svelte';
import { widgetMountRegistry } from '../../widget-mount-registry';

class FakeIntersectionObserver {
  static instances: FakeIntersectionObserver[] = [];
  static options: IntersectionObserverInit | undefined;

  callback: IntersectionObserverCallback;
  elements = new Set<Element>();

  constructor(callback: IntersectionObserverCallback, options?: IntersectionObserverInit) {
    this.callback = callback;
    FakeIntersectionObserver.options = options;
    FakeIntersectionObserver.instances.push(this);
  }

  observe(target: Element) {
    this.elements.add(target);
  }

  unobserve(target: Element) {
    this.elements.delete(target);
  }

  disconnect() {
    this.elements.clear();
  }

  takeRecords(): IntersectionObserverEntry[] {
    return [];
  }

  trigger(isIntersecting: boolean) {
    const entries = [...this.elements].map(target => ({ isIntersecting, target }) as IntersectionObserverEntry);
    this.callback(entries, this as unknown as IntersectionObserver);
  }
}

function child(marker = 'child') {
  return createRawSnippet(() => ({
    render: () => `<span data-testid="${marker}">${marker}</span>`
  }));
}

beforeEach(() => {
  widgetMountRegistry.clear();
  FakeIntersectionObserver.instances = [];
  FakeIntersectionObserver.options = undefined;
});

afterEach(() => {
  cleanup();
  widgetMountRegistry.clear();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('LazyMount', () => {
  it('reserves a fixed height and withholds the child until it is near the viewport', async () => {
    vi.stubGlobal('IntersectionObserver', FakeIntersectionObserver);
    const { container } = render(LazyMount, {
      props: { height: 344, label: 'Loading chart', children: child() }
    });

    const root = container.querySelector('.lazy-mount') as HTMLElement;
    const placeholder = container.querySelector('.lazy-mount-placeholder') as HTMLElement;
    expect(root.style.height).toBe('344px');
    expect(placeholder.getAttribute('aria-busy')).toBe('true');
    expect(placeholder.textContent).toContain('Loading chart');
    // No focusable control before the real content mounts.
    expect(placeholder.querySelector('button, a, input, select, textarea, [tabindex]')).toBeNull();
    expect(container.querySelector('[data-testid="child"]')).toBeNull();
    expect(FakeIntersectionObserver.options?.rootMargin).toBe('400px');

    FakeIntersectionObserver.instances[0].trigger(true);
    await tick();

    expect(container.querySelector('[data-testid="child"]')).not.toBeNull();
    expect(container.querySelector('.lazy-mount-placeholder')).toBeNull();
    expect((container.querySelector('.lazy-mount') as HTMLElement).style.height).toBe('');
  });

  it('mounts immediately when IntersectionObserver is unavailable', () => {
    const { container } = render(LazyMount, {
      props: { height: 240, label: 'Loading plugin widget', children: child() }
    });
    expect(container.querySelector('[data-testid="child"]')).not.toBeNull();
  });

  it('shows the unloaded card when the mounted cap evicts an off-screen widget', async () => {
    vi.stubGlobal('IntersectionObserver', FakeIntersectionObserver);
    const { container } = render(LazyMount, {
      props: { height: 240, label: 'Loading plugin widget', mountKey: 'message:1:widget', children: child() }
    });

    expect((container.querySelector('.lazy-mount') as HTMLElement).style.height).toBe('240px');
    FakeIntersectionObserver.instances[0].trigger(true);
    await tick();
    expect(container.querySelector('[data-testid="child"]')).not.toBeNull();

    // Scroll the widget off-screen, then mount enough widgets to exceed the
    // shared cap. This widget is the least recently visible victim.
    FakeIntersectionObserver.instances[0].trigger(false);
    for (let index = 0; index < 24; index += 1) {
      widgetMountRegistry.acquire(`filler-${index}`, () => {});
      widgetMountRegistry.setIntersecting(`filler-${index}`, false);
    }
    await tick();

    const evicted = container.querySelector('.lazy-mount-placeholder--evicted') as HTMLElement;
    expect(evicted).not.toBeNull();
    expect(evicted.textContent).toContain('Widget unloaded to save memory');
    const reload = container.querySelector('.lazy-mount-placeholder--evicted button') as HTMLButtonElement;
    expect(reload).not.toBeNull();
    expect(container.querySelector('[data-testid="child"]')).toBeNull();

    await fireEvent.click(reload);
    await tick();
    expect(container.querySelector('[data-testid="child"]')).not.toBeNull();
    expect(container.querySelector('.lazy-mount-placeholder--evicted')).toBeNull();
  });
});
