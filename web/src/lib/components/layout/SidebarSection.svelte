<script lang="ts">
  import { ChevronRight } from '@lucide/svelte';
  import type { Snippet } from 'svelte';

  let {
    id,
    title,
    label,
    open,
    ontoggle,
    action,
    children
  }: {
    id: string;
    title: string;
    /** Accessible region name when it must differ from the visible heading. */
    label?: string;
    open: boolean;
    ontoggle: () => void;
    action?: Snippet;
    children: Snippet;
  } = $props();
</script>

<section class="sidebar-section" aria-label={label ?? title}>
  <div class="sidebar-label">
    <button
      class="sidebar-section-toggle"
      type="button"
      id="{id}-toggle"
      aria-expanded={open}
      aria-controls="{id}-content"
      onclick={ontoggle}
    >
      <ChevronRight class="icon-sm sidebar-section-chevron{open ? ' is-open' : ''}" aria-hidden="true" />
      <span>{title}</span>
    </button>
    {#if action}
      <span class="sidebar-section-action">{@render action()}</span>
    {/if}
  </div>
  <div id="{id}-content" class="sidebar-section-body" hidden={!open}>
    {@render children()}
  </div>
</section>
