<script lang="ts">
  import type { WidgetNodeProps } from './types';

  let { node, renderChild, depth }: WidgetNodeProps = $props();
  const title = $derived(typeof node.props.title === 'string' ? node.props.title : '');
</script>

<section class="widget-card">
  {#if title}
    <p class="widget-card-title">{title}</p>
  {/if}
  {#each node.children as child, index (child + index)}
    {@render renderChild(child, depth + 1)}
  {/each}
</section>
