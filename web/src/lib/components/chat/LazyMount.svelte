<script module lang="ts">
  let nextMountInstance = 0;
</script>

<script lang="ts">
  import { onMount, untrack, type Snippet } from 'svelte';
  import { widgetMountRegistry } from '../../widget-mount-registry';

  let {
    height,
    label,
    mountKey = '',
    eager = false,
    class: className = '',
    children
  }: {
    /** Fixed height reserved while the child is not mounted, in CSS pixels. */
    height: number;
    /** Short, non-interactive label announced while loading. */
    label: string;
    /**
     * Present for plugin iframes so the tab-wide mounted-widget cap applies.
     * Charts pass no key and are never evicted.
     */
    mountKey?: string;
    eager?: boolean;
    class?: string;
    children: Snippet;
  } = $props();

  const instanceId = untrack(() => (mountKey ? `${mountKey}#${++nextMountInstance}` : ''));

  let mounted = $state(untrack(() => eager));
  let evicted = $state(false);
  let host = $state<HTMLElement>();

  onMount(() => {
    if (eager && instanceId) {
      widgetMountRegistry.acquire(instanceId, evict);
    }
    if (mounted) {
      return () => {
        if (instanceId) widgetMountRegistry.release(instanceId);
      };
    }
    // jsdom and browsers without IntersectionObserver mount eagerly; the
    // placeholder must never hide content permanently.
    if (typeof IntersectionObserver !== 'function' || !host) {
      becomeMounted();
      return () => {
        if (instanceId) widgetMountRegistry.release(instanceId);
      };
    }
    const observer = new IntersectionObserver(
      entries => {
        const entry = entries[entries.length - 1];
        if (!entry) return;
        if (instanceId) widgetMountRegistry.setIntersecting(instanceId, entry.isIntersecting);
        if (entry.isIntersecting && !evicted) becomeMounted();
      },
      { rootMargin: '400px' }
    );
    observer.observe(host);
    return () => {
      observer.disconnect();
      if (instanceId) widgetMountRegistry.release(instanceId);
    };
  });

  function becomeMounted() {
    if (instanceId) {
      if (widgetMountRegistry.acquire(instanceId, evict)) mounted = true;
      return;
    }
    mounted = true;
  }

  function evict() {
    mounted = false;
    evicted = true;
  }

  function reload() {
    evicted = false;
    becomeMounted();
  }
</script>

<div
  class="lazy-mount {className}"
  class:lazy-mount--pending={!mounted}
  bind:this={host}
  style:height={mounted ? undefined : `${height}px`}
>
  {#if mounted}
    {@render children()}
  {:else if evicted}
    <div class="lazy-mount-placeholder lazy-mount-placeholder--evicted">
      <p class="lazy-mount-label">Widget unloaded to save memory</p>
      <button class="btn btn--secondary btn--sm" type="button" onclick={reload}>Reload</button>
    </div>
  {:else}
    <div class="lazy-mount-placeholder" aria-busy="true" role="status" aria-label={label}>
      <span class="lazy-mount-label">{label}</span>
    </div>
  {/if}
</div>
